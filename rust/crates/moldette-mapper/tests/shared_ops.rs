use std::borrow::Cow;
use std::thread;

use moldette_core::{Field, FieldRecord, Mapped, OutputSchema, Type, Value};
use moldette_mapper::{
    Candidate, Classifier, ClassifierRule, Comparison, Condition, MapperSpec, Op, Ops, Rule,
    Unmatched,
};

const TIME: &str = "[year]-[month]-[day] [hour]:[minute]:[second]";
const SKU: &str = r"sku (B-\d+)";

fn schema() -> OutputSchema {
    OutputSchema::builder("order", 1)
        .field(Field::new("sku", Type::String))
        .field(Field::new("family", Type::String))
        .field(Field::new("number", Type::Int))
        .field(Field::new("amount", Type::Float))
        .field(Field::new("shipped_at", Type::Timestamp))
        .field(Field::new("packed_at", Type::Timestamp))
        .field(Field::new("parts", Type::String).list())
        .field(Field::new("codes", Type::Int).list())
        .field(Field::new("label", Type::String))
        .field(Field::new("tier", Type::String))
        .build()
        .expect("valid schema")
}

fn record<'a>(fields: &[(&'a str, &'a str)]) -> FieldRecord<'a> {
    let mut record = FieldRecord::new();
    for &(name, text) in fields {
        record.insert(name, text);
    }
    record
}

fn owned(fields: &[(&str, &str)]) -> FieldRecord<'static> {
    let mut record = FieldRecord::new();
    for &(name, text) in fields {
        record.insert(name.to_owned(), text.to_owned());
    }
    record
}

fn emptied<'m>(mapped: &'m Mapped<'_>) -> Vec<(&'m str, &'m str)> {
    let fields = mapped.emptied();
    fields.map(|field| (field.name(), field.by())).collect()
}

fn sku_spec() -> MapperSpec {
    let sku = || Ops::new().extract(SKU);
    MapperSpec::builder(schema())
        .explicit_rules()
        .rule(Rule::new("sku", "note").with_ops(sku()))
        .rule(Rule::new("family", "note").with_ops(sku().split('-', 0)))
        .rule(Rule::new("number", "note").with_ops(sku().split('-', 1)))
        .rule(Rule::new("parts", "note").with_ops(sku().split_all('-').lowercase()))
        .rule(Rule::constant("tier", "large").when(
            Condition::compare("note", Comparison::Greater, "100").with_ops(sku().split('-', 1)),
        ))
        .build()
        .expect("valid rules")
}

#[test]
fn rules_with_the_same_leading_ops_take_the_values_that_each_gives_alone() {
    let spec = sku_spec();
    let fields = [("note", "order 7 sku B-120 x2")];
    for record in [record(&fields), owned(&fields)] {
        let mapped = spec.map(&record);
        assert_eq!(mapped.get("sku"), Some(&Value::Str("B-120".into())));
        assert_eq!(mapped.get("family"), Some(&Value::Str("B".into())));
        assert_eq!(mapped.get("number"), Some(&Value::Int(120)));
        let parts = vec![Value::Str("b".into()), Value::Str("120".into())];
        assert_eq!(mapped.get("parts"), Some(&Value::List(parts)));
        assert_eq!(mapped.get("tier"), Some(&Value::Str("large".into())));
        assert_eq!(emptied(&mapped), []);
    }
}

#[test]
fn rules_with_the_same_leading_ops_report_the_op_that_gives_no_text() {
    let spec = sku_spec();
    let fields = [("note", "order 7 x2")];
    for record in [record(&fields), owned(&fields)] {
        let mapped = spec.map(&record);
        assert_eq!(
            emptied(&mapped),
            [
                ("sku", "extract"),
                ("family", "extract"),
                ("number", "extract"),
                ("parts", "extract"),
            ]
        );
        assert_eq!(mapped.get("tier"), None);
    }
    let mapped = spec.map(&FieldRecord::new());
    assert_eq!(emptied(&mapped), []);
    assert_eq!(mapped.get("sku"), None);
}

#[test]
fn threads_that_share_a_spec_take_the_values_of_one_thread() {
    let spec = sku_spec();
    let texts = ["order 7 sku B-120 x2", "sku B-7", "order 9", ""];
    let expected: Vec<_> = (texts.iter())
        .map(|text| spec.map(&record(&[("note", text)])).into_owned())
        .collect();
    thread::scope(|scope| {
        for _ in 0..4 {
            scope.spawn(|| {
                let mut scratch = spec.scratch();
                for _ in 0..50 {
                    for (text, expected) in texts.iter().zip(&expected) {
                        let record = owned(&[("note", text)]);
                        let context = Default::default();
                        let mapped = spec.map_with_scratch(&record, &context, &mut scratch);
                        assert_eq!(&mapped, expected);
                    }
                }
            });
        }
    });
}

#[derive(Debug)]
struct StripPrefix(char);

impl Op for StripPrefix {
    fn apply<'a>(&'a self, text: &'a str) -> Option<Cow<'a, str>> {
        Some(Cow::Borrowed(text.strip_prefix(self.0).unwrap_or(text)))
    }

    fn name(&self) -> &str {
        "strip_prefix"
    }
}

struct Picks(u64);

impl Picks {
    fn below(&mut self, count: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 24) as usize % count
    }

    fn one_in(&mut self, count: usize) -> bool {
        self.below(count) == 0
    }

    fn of<T: Copy>(&mut self, items: &[T]) -> T {
        items[self.below(items.len())]
    }
}

const SOURCES: [&str; 6] = ["note", "memo", "line", "kind", "grade", "gone"];
const TEXTS: [&str; 10] = [
    "order 7 sku B-120 x2 at 2026-03-04 10:20:30",
    " sku B-7 ",
    "SKU b-9 at 2026-01-02 03:04:05",
    "#sku B-1,sku B-22,C-3",
    "12-34-56",
    "9.5",
    "B",
    "#",
    "  ",
    "",
];

struct Generator {
    picks: Picks,
    custom: Ops,
}

impl Generator {
    fn op(&mut self, ops: Ops, kind: usize) -> Ops {
        let table = [("B-120", "big"), ("B", "b"), ("b-9", "B-9")];
        match kind {
            0 => ops.trim(),
            1 => ops.split(' ', 1),
            2 => ops.split('-', 0),
            3 => ops.split('-', 1),
            4 => ops.extract(SKU),
            5 => ops.extract(r"(?i)sku (\w-\d+)"),
            6 => ops.extract(r"at (\S+ \S+)"),
            7 => ops.extract(r"(\d+)"),
            8 => ops.replace(r"\d", "#"),
            9 => ops.lowercase(),
            10 => ops.uppercase(),
            11 => ops.lookup(table),
            12 => ops.lookup_with(table, Unmatched::Keep),
            13 => ops.timestamp([TIME]),
            14 => ops.classify([("B-1", "one"), ("^B", "other")]),
            15 => ops.empty_as_none(),
            _ => ops.via(StripPrefix('#')),
        }
    }

    /// One of a few leading parts, so that sources often start alike, and up
    /// to two more ops. A leading custom op is the same one each time.
    fn ops(&mut self) -> Ops {
        const LEADING: [&[usize]; 12] = [
            &[4],
            &[4],
            &[0, 4],
            &[5, 9],
            &[5, 9, 12],
            &[6],
            &[6, 13],
            &[0],
            &[8],
            &[16, 7],
            &[4, 16],
            &[],
        ];
        let leading = self.picks.of(&LEADING);
        let more = self.picks.below(3);
        let (first, leading) = match leading.split_first() {
            Some((16, leading)) => (self.custom.clone(), leading),
            _ => (Ops::new(), leading),
        };
        let kinds = leading.iter().copied().chain((0..more).map(|_| usize::MAX));
        kinds.fold(first, |ops, kind| {
            let kind = if kind == usize::MAX {
                self.picks.below(17)
            } else {
                kind
            };
            self.op(ops, kind)
        })
    }

    fn candidate(&mut self) -> Candidate {
        let candidate = match self.picks.below(4) {
            0 => Candidate::template("{note}|{memo}"),
            _ => Candidate::new(self.picks.of(&SOURCES)),
        };
        candidate.with_ops(self.ops())
    }

    fn test(&mut self) -> Condition {
        let field = self.picks.of(&SOURCES);
        let condition = match self.picks.below(5) {
            0 => Condition::equals(field, "B-120"),
            1 => Condition::one_of(field, ["b", "B-7", "big"]),
            2 => Condition::matches(field, "B"),
            3 => Condition::compare(field, Comparison::Greater, "8"),
            _ => return Condition::exists(field),
        };
        condition.with_ops(self.ops())
    }

    fn condition(&mut self) -> Condition {
        match self.picks.below(6) {
            0 => Condition::all([self.test(), self.test()]),
            1 => Condition::any([self.test(), self.test()]),
            2 => Condition::expression("matches(note, 'B-1')"),
            _ => self.test(),
        }
    }

    fn rule(&mut self, field: &Field) -> Rule {
        let target = field.name();
        let rule = match self.picks.below(10) {
            0 => Rule::coalesce(target, ["gone", "memo", "note"]),
            1 => Rule::template(target, "{note}|{memo}"),
            2 => Rule::constant(target, "sku B-120 at 2026-03-04 10:20:30"),
            3 | 4 => {
                let count = 1 + self.picks.below(3);
                Rule::candidates(target, (0..count).map(|_| self.candidate()))
            }
            5 if !field.is_list() => return Rule::expression(target, "memo"),
            _ => Rule::new(target, self.picks.of(&SOURCES)),
        };
        let mut rule = rule.with_ops(self.ops());
        if field.is_list() && !self.picks.one_in(4) {
            rule = rule.split_all(',');
            if self.picks.one_in(2) {
                rule = rule.with_ops(self.ops());
            }
        }
        if self.picks.one_in(4) {
            rule = rule.fallback(self.picks.of(&SOURCES));
        }
        let takes_zero = matches!(field.ty(), Type::String | Type::Int | Type::Float);
        if takes_zero && !field.is_list() && self.picks.one_in(5) {
            rule = rule.default("0");
        }
        rule
    }

    fn classifier(&mut self, field: &str) -> Classifier {
        let classifier = match self.picks.below(3) {
            0 => Classifier::template("{note}|{memo}", [field]),
            _ => Classifier::new(self.picks.of(&["note", "memo", "line"]), [field]),
        };
        let mut classifier = classifier.with_ops(self.ops());
        for value in ["B-120", "b", "#"] {
            let rule = match self.picks.below(3) {
                0 => ClassifierRule::without_pattern(self.condition()),
                1 => ClassifierRule::new(value).when(self.condition()),
                _ => ClassifierRule::new(value),
            };
            classifier = classifier.rule(rule.value(field, value));
        }
        if self.picks.one_in(2) {
            classifier = classifier.default(field, "B");
        }
        classifier
    }

    fn spec(&mut self) -> MapperSpec {
        let schema = schema();
        let mut builder = MapperSpec::builder(schema.clone());
        for field in ["kind", "grade"] {
            if self.picks.one_in(2) {
                builder = builder.classifier(self.classifier(field));
            }
        }
        for field in schema.fields() {
            for _ in 0..self.picks.below(3) {
                let condition = self.condition();
                builder = builder.rule(self.rule(field).when(condition));
            }
            if !self.picks.one_in(4) {
                builder = builder.rule(self.rule(field));
            }
        }
        builder.build().expect("valid rules")
    }

    fn fields(&mut self) -> Vec<(&'static str, Vec<&'static str>)> {
        let mut fields = Vec::new();
        for name in ["note", "memo", "line"] {
            match self.picks.below(6) {
                0 => {}
                1 => fields.push((name, vec![self.picks.of(&TEXTS), self.picks.of(&TEXTS)])),
                _ => fields.push((name, vec![self.picks.of(&TEXTS)])),
            }
        }
        fields
    }
}

fn filled<'a>(fields: &[(&'a str, Vec<&'a str>)], own: bool) -> FieldRecord<'a> {
    let text = |text: &'a str| match own {
        true => Cow::Owned(text.to_owned()),
        false => Cow::Borrowed(text),
    };
    let mut record = FieldRecord::new();
    for (name, texts) in fields {
        match texts[..] {
            [one] => record.insert(*name, text(one)),
            _ => record.insert_list(*name, texts.iter().copied().map(text).collect()),
        }
    }
    record
}

#[test]
fn random_rules_take_the_values_of_an_explanation_which_shares_nothing() {
    let mut generator = Generator {
        picks: Picks(0x9E37_79B9_7F4A_7C15),
        custom: Ops::new().via(StripPrefix('#')),
    };
    for number in 0..150 {
        let spec = generator.spec();
        let mut scratch = spec.scratch();
        for _ in 0..12 {
            let fields = generator.fields();
            for own in [false, true] {
                let record = filled(&fields, own);
                let (expected, _) = spec.explain(&record);
                assert_eq!(spec.map(&record), expected, "spec {number}: {fields:?}");
                let context = Default::default();
                let mapped = spec.map_with_scratch(&record, &context, &mut scratch);
                assert_eq!(mapped, expected, "spec {number}: {fields:?}");
            }
        }
    }
}
