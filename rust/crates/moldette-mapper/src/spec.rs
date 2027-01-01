use moldette_core::{
    Context, Explain, FieldRecord, Mapped, OutputSchema, RegexLimits, SpecError,
    validate_field_names,
};

use moldette_expr::{Memo, share_parts};

use crate::classifier::{Classifier, CompiledClassifier};
use crate::kept::Kept;
use crate::op::{CompiledOp, MapScratch};
use crate::recorder::{Discard, ExplainRecorder, Recorder};
use crate::rule::{CompiledRule, Rule};
use crate::shared::share_ops;
use crate::source::{Fields, More};
use crate::telemetry;

/// Rules for every field of an output schema, validated and immutable.
///
/// A schema field without a rule reads the source field of the same name,
/// unless the spec was built with [`MapperSpecBuilder::explicit_rules`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MapperSpec {
    schema: OutputSchema,
    classifiers: Vec<CompiledClassifier>,
    rules: Vec<Vec<CompiledRule>>,
    /// How many results the conditions of the classifiers and the expressions
    /// of the rules share. They are apart, as a rule reads the fields that the
    /// classifiers give.
    classifier_parts: usize,
    rule_parts: usize,
    /// How many texts the sources of the classifiers and of the rules keep
    /// after leading ops that they have in common (#376).
    classifier_texts: usize,
    rule_texts: usize,
    regex_limits: RegexLimits,
}

impl MapperSpec {
    pub fn builder(schema: OutputSchema) -> MapperSpecBuilder {
        MapperSpecBuilder {
            schema,
            classifiers: Vec::new(),
            rules: Vec::new(),
            explicit_rules: false,
            regex_limits: RegexLimits::default(),
        }
    }

    pub fn schema(&self) -> &OutputSchema {
        &self.schema
    }

    /// Maps one record with an empty [`Context`]. Output field names, lookup
    /// values and constants borrow from the spec, and other text values borrow
    /// from the record.
    pub fn map<'a>(&'a self, record: &FieldRecord<'a>) -> Mapped<'a> {
        self.map_with(record, &Context::default())
    }

    /// Maps one record like [`MapperSpec::map`] with what `context` tells
    /// about it.
    pub fn map_with<'a>(&'a self, record: &FieldRecord<'a>, context: &Context) -> Mapped<'a> {
        self.run(record, context, &mut Discard, &mut MapScratch::default())
    }

    #[doc(hidden)]
    pub fn scratch(&self) -> MapScratch {
        let mut locations = Vec::new();
        let classifiers = self.classifiers.iter().flat_map(CompiledClassifier::ops);
        let rules = self.rules.iter().flatten().flat_map(CompiledRule::ops);
        for op in classifiers.chain(rules) {
            if let CompiledOp::Extract { regex, .. } = op {
                locations.push(regex.capture_locations());
            }
        }
        MapScratch { locations }
    }

    /// Maps one record like [`MapperSpec::map_with`], reusing the buffers of
    /// `scratch`.
    #[doc(hidden)]
    pub fn map_with_scratch<'a>(
        &'a self,
        record: &FieldRecord<'a>,
        context: &Context,
        scratch: &mut MapScratch,
    ) -> Mapped<'a> {
        self.run(record, context, &mut Discard, scratch)
    }

    /// Maps one record like [`MapperSpec::map`] and records, for each field,
    /// the sources read, the output of each op and the converted value.
    pub fn explain<'a>(&'a self, record: &FieldRecord<'a>) -> (Mapped<'a>, Explain<'a>) {
        self.explain_with(record, &Context::default())
    }

    /// Explains one record like [`MapperSpec::explain`] with what `context`
    /// tells about it.
    pub fn explain_with<'a>(
        &'a self,
        record: &FieldRecord<'a>,
        context: &Context,
    ) -> (Mapped<'a>, Explain<'a>) {
        let mut recorder = ExplainRecorder::new(&self.schema);
        let mapped = self.run(record, context, &mut recorder, &mut MapScratch::default());
        (mapped, recorder.finish())
    }

    fn run<'a, R: Recorder<'a>>(
        &'a self,
        record: &FieldRecord<'a>,
        context: &Context,
        recorder: &mut R,
        scratch: &mut MapScratch,
    ) -> Mapped<'a> {
        telemetry::map_span(&self.schema).in_scope(|| {
            if self.classifiers.is_empty() && self.rule_parts == 0 && self.rule_texts == 0 {
                self.run_rules(Fields::new(record), context, recorder, scratch)
            } else {
                self.run_all(record, context, recorder, scratch)
            }
        })
    }

    /// Runs the classifiers and then the rules, with the results that their
    /// expressions share and the texts that their sources keep.
    #[inline(never)]
    fn run_all<'a, R: Recorder<'a>>(
        &'a self,
        record: &FieldRecord<'a>,
        context: &Context,
        recorder: &mut R,
        scratch: &mut MapScratch,
    ) -> Mapped<'a> {
        let mut more = More {
            classified: None,
            memo: memo::<R>(self.classifier_parts),
            kept: kept::<R>(self.classifier_texts),
        };
        if !self.classifiers.is_empty() {
            let count = self.classifiers.iter().map(CompiledClassifier::field_count);
            let mut classified = FieldRecord::with_capacity(count.sum());
            let fields = Fields::with(record, &more);
            for classifier in &self.classifiers {
                classifier.run(fields, context, &mut classified, recorder, scratch);
            }
            more.classified = Some(classified);
        }
        more.memo = memo::<R>(self.rule_parts);
        more.kept = kept::<R>(self.rule_texts);
        self.run_rules(Fields::with(record, &more), context, recorder, scratch)
    }

    fn run_rules<'a, R: Recorder<'a>>(
        &'a self,
        fields: Fields<'_, 'a>,
        context: &Context,
        recorder: &mut R,
        scratch: &mut MapScratch,
    ) -> Mapped<'a> {
        let mut mapped = Mapped::with_capacity(self.schema.fields().len());
        for (field, rules) in self.schema.fields().iter().zip(&self.rules) {
            recorder.field(field.name());
            let mut rules = rules.iter().enumerate();
            if let Some((_, rule)) = rules.find(|(position, rule)| {
                rule.applies(*position, fields, context, recorder, scratch)
            }) {
                rule.run(field, fields, context, &mut mapped, recorder, scratch);
            }
        }
        mapped
    }
}

/// The results that expressions share for one record. An explanation shows what
/// each expression reads and runs, so they share nothing then.
fn memo<'a, R: Recorder<'a>>(parts: usize) -> Option<Memo<'a>> {
    (parts > 0 && !R::RECORDS).then(|| Memo::new(parts))
}

/// The texts that sources keep for one record. An explanation shows the ops
/// that each source runs, so they keep none then.
fn kept<'a, R: Recorder<'a>>(texts: usize) -> Option<Kept<'a>> {
    (texts > 0 && !R::RECORDS).then(|| Kept::new(texts))
}

pub struct MapperSpecBuilder {
    schema: OutputSchema,
    classifiers: Vec<Classifier>,
    rules: Vec<Rule>,
    explicit_rules: bool,
    regex_limits: RegexLimits,
}

impl MapperSpecBuilder {
    /// Adds a classifier, whose fields the rules read like those of the
    /// record. A field of the record with the same name is not read when the
    /// classifier gives a value (#320).
    pub fn classifier(mut self, classifier: Classifier) -> Self {
        self.classifiers.push(classifier);
        self
    }

    pub fn rule(mut self, rule: Rule) -> Self {
        self.rules.push(rule);
        self
    }

    /// Leaves a schema field without a rule absent instead of reading the
    /// source field of the same name. The field is not reported as emptied,
    /// and [`MapperSpec::explain`] records it with no reads.
    pub fn explicit_rules(mut self) -> Self {
        self.explicit_rules = true;
        self
    }

    /// Fails an `extract` or `classify` pattern or one of a classifier whose
    /// compiled form is larger than `bytes`, and the patterns of a `classify`
    /// op or a classifier that require no text when they are larger together;
    /// 10 MiB by default (#193, #316).
    pub fn regex_size_limit(mut self, bytes: usize) -> Self {
        self.regex_limits.size = bytes;
        self
    }

    /// Caps the lazy DFA cache of an `extract` pattern, which each thread
    /// keeps, at `bytes`; 2 MiB by default (#193).
    pub fn regex_cache_limit(mut self, bytes: usize) -> Self {
        self.regex_limits.cache = bytes;
        self
    }

    /// Caps the lazy DFA cache of the patterns of a `classify` op or a
    /// classifier, which each thread keeps, at `bytes`; 32 MiB by default
    /// (#193).
    pub fn classify_cache_limit(mut self, bytes: usize) -> Self {
        self.regex_limits.classify_cache = bytes;
        self
    }

    /// Accepts `extract`, `replace` and `classify` patterns, and those of
    /// conditions and classifiers, with look-around, backreferences, atomic
    /// groups or possessive repetitions, which may take `steps` steps each
    /// time the op or the classifier runs or the condition is tested. An op or
    /// a classifier that needs more gives no value, and a condition that needs
    /// more does not hold. 0, the default, rejects such patterns (#196).
    pub fn backtrack_steps(mut self, steps: u64) -> Self {
        self.regex_limits.backtrack_steps = steps;
        self
    }

    /// Fails when a rule targets a field missing from the schema or follows
    /// a rule of the same field that has no condition, when two classifiers
    /// give the same field, or when an argument of an op, a condition or a
    /// classifier is not valid.
    pub fn build(self) -> Result<MapperSpec, SpecError> {
        let span = telemetry::build_span(&self.schema, self.rules.len(), self.explicit_rules);
        span.in_scope(|| self.compile().inspect_err(telemetry::spec_error))
    }

    fn compile(self) -> Result<MapperSpec, SpecError> {
        for (i, rule) in self.rules.iter().enumerate() {
            if self.schema.field(&rule.target).is_none() {
                return Err(SpecError::UnknownField(rule.target.clone()));
            }
            if self.rules[..i]
                .iter()
                .any(|r| r.target == rule.target && !r.is_conditional())
            {
                return Err(SpecError::DuplicateRule(rule.target.clone()));
            }
        }
        let names = self.classifiers.iter().flat_map(|c| &c.fields);
        validate_field_names(names.map(String::as_str))?;
        let mut classifiers = (self.classifiers.into_iter())
            .map(|classifier| classifier.compile(&self.regex_limits))
            .collect::<Result<Vec<_>, _>>()?;
        let mut declared = self.rules;
        let mut rules = Vec::with_capacity(self.schema.fields().len());
        for field in self.schema.fields() {
            let (mut of_field, rest): (Vec<Rule>, Vec<Rule>) = declared
                .into_iter()
                .partition(|rule| rule.target == field.name());
            declared = rest;
            if of_field.is_empty() && !self.explicit_rules {
                of_field.push(Rule::new(field.name(), field.name()));
            }
            rules.push(
                of_field
                    .into_iter()
                    .map(|rule| rule.compile(field, &self.regex_limits))
                    .collect::<Result<Vec<_>, _>>()?,
            );
        }
        let classifier_ops = classifiers.iter_mut().flat_map(CompiledClassifier::ops_mut);
        let rule_ops = (rules.iter_mut().flatten()).flat_map(CompiledRule::ops_mut);
        let mut next = 0;
        for op in classifier_ops.chain(rule_ops) {
            if let CompiledOp::Extract { slot, .. } = op {
                *slot = next;
                next += 1;
            }
        }
        let mut expressions = Vec::new();
        for classifier in &mut classifiers {
            classifier.expressions_mut(&mut expressions);
        }
        let classifier_parts = share_parts(&mut expressions);
        let mut expressions = Vec::new();
        for rule in rules.iter_mut().flatten() {
            rule.expressions_mut(&mut expressions);
        }
        let rule_parts = share_parts(&mut expressions);
        let mut sites = Vec::new();
        for classifier in &mut classifiers {
            classifier.sites(&mut sites);
        }
        let classifier_texts = share_ops(sites);
        let mut sites = Vec::new();
        for (field, rules) in self.schema.fields().iter().zip(&mut rules) {
            for rule in rules {
                rule.sites(field, &mut sites);
            }
        }
        let rule_texts = share_ops(sites);
        Ok(MapperSpec {
            schema: self.schema,
            classifier_parts,
            rule_parts,
            classifier_texts,
            rule_texts,
            classifiers,
            rules,
            regex_limits: self.regex_limits,
        })
    }
}

#[cfg(test)]
mod tests {
    use moldette_core::PatternErrorKind;
    use std::borrow::Cow;
    use std::sync::Arc;
    use std::{panic, thread};

    use moldette_core::{
        EmptiedField, ExplainField, ExplainRead, ExplainSource, ExplainStep, Field, Timestamp,
        Type, Value,
    };

    use super::*;
    use crate::{
        Candidate, ClassifierRule, Comparison, Condition, Op, Ops, TimestampDefaults, Unmatched,
    };

    fn emptied<'m>(mapped: &'m Mapped<'_>) -> Vec<(&'m str, &'m str)> {
        let fields = mapped.emptied();
        fields.map(|field| (field.name(), field.by())).collect()
    }

    const LOG_TIME: &str =
        "[day]/[month repr:short]/[year]:[hour]:[minute]:[second] [offset_hour][offset_minute]";
    const LOCAL_TIME: &str = "[year]-[month]-[day] [hour]:[minute]:[second]";
    const UNIX_TIME: &str = "[unix_timestamp]";

    #[derive(Debug)]
    struct Reject;

    impl Op for Reject {
        fn apply<'a>(&'a self, _text: &'a str) -> Option<Cow<'a, str>> {
            None
        }

        fn name(&self) -> &str {
            "reject"
        }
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

    #[derive(Debug)]
    struct Cents;

    impl Op for Cents {
        fn apply<'a>(&'a self, text: &'a str) -> Option<Cow<'a, str>> {
            let cents: u64 = text.parse().ok()?;
            Some(Cow::Owned(format!("{}.{:02}", cents / 100, cents % 100)))
        }

        fn name(&self) -> &str {
            "cents"
        }
    }

    #[derive(Debug)]
    struct PanicsOnEmpty;

    impl Op for PanicsOnEmpty {
        fn apply<'a>(&'a self, text: &'a str) -> Option<Cow<'a, str>> {
            assert!(!text.is_empty(), "empty order id");
            Some(Cow::Borrowed(text))
        }

        fn name(&self) -> &str {
            "panics_on_empty"
        }
    }

    fn order_schema() -> OutputSchema {
        OutputSchema::builder("order", 1)
            .field(Field::new("order_id", Type::String).required())
            .field(Field::new("quantity", Type::Int))
            .field(Field::new("amount", Type::Float))
            .field(Field::new("paid", Type::Bool))
            .field(Field::new("ordered_at", Type::Timestamp))
            .build()
            .expect("valid schema")
    }

    fn order_spec() -> MapperSpec {
        MapperSpec::builder(order_schema())
            .rule(Rule::new("order_id", "id").fallback("order_no"))
            .rule(Rule::new("quantity", "qty").trim().fallback("count"))
            .rule(Rule::new("amount", "total").via(StripPrefix('$')))
            .rule(Rule::new("ordered_at", "at").timestamp([LOG_TIME, LOCAL_TIME, UNIX_TIME]))
            .build()
            .expect("valid rules")
    }

    fn map_with(rule: Rule, fields: &[(&str, &str)]) -> Mapped<'static> {
        let spec = MapperSpec::builder(order_schema())
            .rule(rule)
            .build()
            .expect("valid rule");
        spec.map(&record(fields)).into_owned()
    }

    fn record<'a>(fields: &[(&'a str, &'a str)]) -> FieldRecord<'a> {
        let mut record = FieldRecord::new();
        for &(name, value) in fields {
            record.insert(name, value);
        }
        record
    }

    #[test]
    fn op_outputs_borrow_from_the_record() {
        let spec = MapperSpec::builder(order_schema())
            .rule(Rule::new("order_id", "raw").trim().split('/', 1))
            .build()
            .expect("valid rule");
        let padded = record(&[("raw", " shop/A-1 ")]);
        assert!(matches!(
            spec.map(&padded).get("order_id"),
            Some(Value::Str(Cow::Borrowed("A-1")))
        ));

        let spec = MapperSpec::builder(order_schema())
            .rule(Rule::new("order_id", "raw").trim().via(StripPrefix('#')))
            .build()
            .expect("valid rule");
        let padded = record(&[("raw", " #A-1 ")]);
        assert!(matches!(
            spec.map(&padded).get("order_id"),
            Some(Value::Str(Cow::Borrowed("A-1")))
        ));
        let shared: Arc<dyn Op> = Arc::new(StripPrefix('#'));
        let shared_spec = MapperSpec::builder(order_schema())
            .rule(Rule::new("order_id", "raw").trim().via(shared))
            .build()
            .expect("valid rule");
        assert!(matches!(
            shared_spec.map(&padded).get("order_id"),
            Some(Value::Str(Cow::Borrowed("A-1")))
        ));
        let mut owned = FieldRecord::new();
        owned.insert("raw", String::from("#A-1"));
        assert_eq!(
            spec.map(&owned).get("order_id"),
            Some(&Value::Str("A-1".into()))
        );
    }

    fn host_spec() -> MapperSpec {
        let schema = OutputSchema::builder("host", 1)
            .field(Field::new("addresses", Type::Ip).list())
            .field(Field::new("ports", Type::Int).list().max_items(3))
            .field(Field::new("tags", Type::String).list())
            .build()
            .expect("valid schema");
        MapperSpec::builder(schema)
            .rule(Rule::new("addresses", "ips").trim().split_all(',').trim())
            .rule(Rule::new("ports", "ports").split_all(','))
            .rule(Rule::new("tags", "tag").trim())
            .build()
            .expect("valid rules")
    }

    #[test]
    fn list_fields_convert_each_item_and_report_the_items_that_fail() {
        let spec = host_spec();
        let mapped = spec.map(&record(&[
            ("ips", " 10.0.0.1, ::1,bad "),
            ("ports", "80,443,8080,9000"),
            ("tag", " web "),
        ]));
        let ip = |text: &str| Value::Ip(text.parse().expect("valid address"));
        assert_eq!(
            mapped.get("addresses"),
            Some(&Value::List(vec![ip("10.0.0.1"), ip("::1")]))
        );
        assert_eq!(mapped.get("ports"), None);
        assert_eq!(
            mapped.get("tags"),
            Some(&Value::List(vec![Value::Str("web".into())]))
        );
        assert_eq!(
            emptied(&mapped),
            [("addresses[2]", "type"), ("ports", "max_items")]
        );

        let mapped = spec.map(&record(&[("ports", "80,443")]));
        assert_eq!(
            mapped.get("ports"),
            Some(&Value::List(vec![Value::Int(80), Value::Int(443)]))
        );
        assert_eq!(mapped.emptied().count(), 0);
    }

    #[test]
    fn owned_values_map_as_borrowed_values_do() {
        let schema = OutputSchema::builder("order", 1)
            .field(Field::new("order_id", Type::String))
            .field(Field::new("quantity", Type::Int))
            .field(Field::new("amount", Type::Float))
            .field(Field::new("ordered_at", Type::Timestamp))
            .field(Field::new("channel", Type::String))
            .field(Field::new("addresses", Type::Ip).list())
            .build()
            .expect("valid schema");
        let spec = MapperSpec::builder(schema)
            .rule(
                Rule::new("order_id", "ref")
                    .extract(r"id=([\w-]+)")
                    .fallback("order_no"),
            )
            .rule(
                Rule::coalesce("quantity", ["qty", "count"])
                    .trim()
                    .split(' ', 0),
            )
            .rule(Rule::new("amount", "total").trim().via(StripPrefix('$')))
            .rule(Rule::new("ordered_at", "at").timestamp([LOCAL_TIME]))
            .rule(Rule::new("channel", "ch").lookup_with([("w", "web")], Unmatched::Keep))
            .rule(Rule::new("addresses", "ips").split_all(',').trim())
            .build()
            .expect("valid rules");
        for fields in [
            &[
                ("ref", "id=A-1 via web"),
                ("qty", " 3 pcs"),
                ("total", " $12.5"),
                ("at", "2026-12-15 10:00:00"),
                ("ch", "w"),
                ("ips", "10.0.0.1, ::1"),
            ][..],
            &[
                ("ref", "none"),
                ("order_no", "B-2"),
                ("count", "x"),
                ("total", "free"),
                ("at", "noon"),
                ("ch", "store"),
                ("ips", "::1,bad"),
            ],
        ] {
            let borrowed = record(fields);
            let owned = borrowed.clone().into_owned();
            let mapped = spec.map(&borrowed);
            assert_eq!(spec.map(&owned), mapped, "{fields:?}");
            assert_eq!(spec.explain(&owned).0, mapped, "{fields:?}");
        }
    }

    #[test]
    fn explain_records_a_read_per_list_item() {
        let spec = host_spec();
        let record = record(&[("ips", " 10.0.0.1,bad ")]);
        let (mapped, explain) = spec.explain(&record);
        assert_eq!(mapped, spec.map(&record));
        let reads = explain.field("addresses").expect("addresses").reads();
        let summary: Vec<_> = reads
            .iter()
            .map(|read| {
                (
                    read.element(),
                    read.text(),
                    read.steps().len(),
                    read.value().is_some(),
                )
            })
            .collect();
        assert_eq!(
            summary,
            [
                (None, Some(" 10.0.0.1,bad "), 1, false),
                (Some(0), Some("10.0.0.1"), 1, true),
                (Some(1), Some("bad"), 1, false),
            ]
        );
    }

    #[test]
    fn list_fields_take_record_lists_as_items() {
        let schema = OutputSchema::builder("host", 1)
            .field(Field::new("ports", Type::Int).list().max_items(3))
            .field(Field::new("tags", Type::String).list().required())
            .field(Field::new("name", Type::String))
            .build()
            .expect("valid schema");
        let spec = MapperSpec::builder(schema)
            .rule(Rule::new("ports", "ports").trim())
            .rule(Rule::new("name", "ports"))
            .build()
            .expect("valid rules");
        let mut record = FieldRecord::new();
        record.insert_list("ports", vec![" 80".into(), "x".into(), "443".into()]);
        record.insert_list("tags", Vec::new());

        let mapped = spec.map(&record);
        assert_eq!(
            mapped.get("ports"),
            Some(&Value::List(vec![Value::Int(80), Value::Int(443)]))
        );
        assert_eq!(mapped.get("tags"), Some(&Value::List(Vec::new())));
        assert_eq!(mapped.get("name"), None);
        assert_eq!(emptied(&mapped), [("ports[1]", "type")]);

        let (_, explain) = spec.explain(&record);
        let reads = explain.field("ports").expect("ports").reads();
        let elements: Vec<_> = reads
            .iter()
            .map(|read| (read.element(), read.text()))
            .collect();
        assert_eq!(
            elements,
            [
                (Some(0), Some(" 80")),
                (Some(1), Some("x")),
                (Some(2), Some("443"))
            ]
        );
        assert!(
            reads
                .iter()
                .all(|read| read.source() == &ExplainSource::Field("ports".into()))
        );

        let mut over = FieldRecord::new();
        over.insert_list(
            "ports",
            vec!["1".into(), "2".into(), "3".into(), "4".into()],
        );
        let mapped = spec.map(&over);
        assert_eq!(mapped.get("ports"), None);
        assert_eq!(emptied(&mapped), [("ports", "max_items")]);
    }

    #[test]
    fn list_ops_and_defaults_fit_the_field() {
        let schema = OutputSchema::builder("host", 1)
            .field(Field::new("name", Type::String))
            .field(Field::new("tags", Type::String).list())
            .build()
            .expect("valid schema");
        let cases = [
            (Rule::new("name", "name").split_all(','), "split.index", ""),
            (
                Rule::new("tags", "tags").split_all(',').split_all(';'),
                "split.index",
                "",
            ),
            (Rule::new("tags", "tags").default("none"), "default", "none"),
        ];
        for (rule, name, value) in cases {
            assert_eq!(
                MapperSpec::builder(schema.clone()).rule(rule).build(),
                Err(SpecError::InvalidArgument {
                    name: name.into(),
                    value: value.into(),
                })
            );
        }
    }

    #[test]
    fn classify_writes_the_value_of_the_first_matching_pattern() {
        let rules = [
            ("timed out|timeout", "timeout"),
            ("failed", "failure"),
            ("time", "time"),
        ];
        let spec = MapperSpec::builder(order_schema())
            .rule(Rule::new("order_id", "message").classify(rules))
            .rule(
                Rule::new("paid", "message")
                    .classify_with([("^payment (accepted|captured)", "true")], "false"),
            )
            .build()
            .expect("valid rules");
        let cases = [
            ("payment timed out after 3000 ms", Some("timeout"), false),
            ("upload failed at the first time", Some("failure"), false),
            ("payment captured", None, true),
        ];
        for (message, kind, paid) in cases {
            let mapped = spec.map(&record(&[("message", message)]));
            match kind {
                Some(kind) => assert!(
                    matches!(mapped.get("order_id"), Some(Value::Str(Cow::Borrowed(value))) if *value == kind),
                    "{message:?}"
                ),
                None => assert_eq!(emptied(&mapped), [("order_id", "classify")]),
            }
            assert_eq!(mapped.get("paid"), Some(&Value::Bool(paid)), "{message:?}");
        }
    }

    #[test]
    fn lookup_values_and_constants_borrow_from_the_spec() {
        let spec = MapperSpec::builder(order_schema())
            .rule(Rule::new("order_id", "channel").lookup([("w", "WEB"), ("s", "STORE")]))
            .rule(Rule::constant("quantity", "1"))
            .build()
            .expect("valid rules");
        let mapped = spec.map(&record(&[("channel", "s")]));
        assert!(matches!(
            mapped.get("order_id"),
            Some(Value::Str(Cow::Borrowed("STORE")))
        ));

        let spec = MapperSpec::builder(order_schema())
            .rule(
                Rule::new("order_id", "channel")
                    .lookup_with([("w", "WEB")], Unmatched::Value("OTHER".into())),
            )
            .build()
            .expect("valid rule");
        assert!(matches!(
            spec.map(&record(&[("channel", "x")])).get("order_id"),
            Some(Value::Str(Cow::Borrowed("OTHER")))
        ));
        assert_eq!(mapped.get("quantity"), Some(&Value::Int(1)));

        let spec = MapperSpec::builder(order_schema())
            .rule(Rule::constant("order_id", "WEB"))
            .build()
            .expect("valid rule");
        assert!(matches!(
            spec.map(&FieldRecord::new()).get("order_id"),
            Some(Value::Str(Cow::Borrowed("WEB")))
        ));
    }

    #[test]
    fn each_op_rewrites_text_or_yields_no_value() {
        let cases = [
            (Rule::new("order_id", "raw").trim(), " A-1\t", Some("A-1")),
            (
                Rule::new("order_id", "raw").split('/', 1),
                "shop/A-1/x",
                Some("A-1"),
            ),
            (
                Rule::new("order_id", "raw").split('/', 3),
                "shop/A-1/x",
                None,
            ),
            (
                Rule::new("order_id", "raw").extract(r"id=(\w+)"),
                "?id=A1&x=2",
                Some("A1"),
            ),
            (
                Rule::new("order_id", "raw").extract(r"id=(\w+)"),
                "?x=2",
                None,
            ),
            (
                Rule::new("order_id", "raw").extract(r"id=(\d+)?"),
                "id=x",
                None,
            ),
            (
                Rule::new("order_id", "raw").lookup([("1", "paid"), ("1", "refunded")]),
                "1",
                Some("paid"),
            ),
            (
                Rule::new("order_id", "raw").lookup([("1", "paid")]),
                "2",
                None,
            ),
            (
                Rule::new("order_id", "raw")
                    .lookup_with([("1", "paid")], Unmatched::Value("other".into())),
                "2",
                Some("other"),
            ),
            (
                Rule::new("order_id", "raw")
                    .lookup_with([("1", "paid")], Unmatched::Value("other".into())),
                "1",
                Some("paid"),
            ),
            (
                Rule::new("order_id", "raw").lookup_with([("1", "paid")], Unmatched::Keep),
                "2",
                Some("2"),
            ),
            (
                Rule::new("order_id", "raw")
                    .trim()
                    .lookup_with([("1", "paid")], Unmatched::Keep),
                " 4625 ",
                Some("4625"),
            ),
            (
                Rule::new("order_id", "raw").lookup_with([("1", "paid")], Unmatched::Absent),
                "2",
                None,
            ),
            (Rule::new("order_id", "raw").empty_as_none(), "", None),
            (Rule::new("order_id", "raw").empty_as_none(), " ", Some(" ")),
            (
                Rule::new("order_id", "raw").timestamp([LOCAL_TIME]),
                "2023-11-14 22:13:20",
                Some("2023-11-14T22:13:20Z"),
            ),
            (
                Rule::new("order_id", "raw")
                    .timestamp([LOCAL_TIME])
                    .split('T', 0),
                "2023-11-14 22:13:20",
                Some("2023-11-14"),
            ),
            (
                Rule::new("order_id", "raw").timestamp([UNIX_TIME]),
                "253402300800",
                None,
            ),
            (
                Rule::new("order_id", "raw").via(Cents),
                "1250",
                Some("12.50"),
            ),
            (Rule::new("order_id", "raw").via(Cents), "12.50", None),
            (
                Rule::new("order_id", "raw").via(Arc::new(Cents) as Arc<dyn Op>),
                "1250",
                Some("12.50"),
            ),
            (
                Rule::new("order_id", "raw").via(Cents).split('.', 0),
                "1250",
                Some("12"),
            ),
        ];
        for (rule, text, expected) in cases {
            let mapped = map_with(rule.clone(), &[("raw", text)]);
            assert_eq!(
                mapped.get("order_id"),
                expected.map(|text| Value::Str(text.into())).as_ref(),
                "{rule:?} on {text:?}"
            );
            assert_eq!(mapped.emptied().count(), usize::from(expected.is_none()));
        }
    }

    #[test]
    fn ops_run_in_order_before_conversion() {
        let fields = [("qty", " 3 pcs")];
        let trimmed_first = map_with(Rule::new("quantity", "qty").trim().split(' ', 0), &fields);
        assert_eq!(trimmed_first.get("quantity"), Some(&Value::Int(3)));

        let split_first = map_with(Rule::new("quantity", "qty").split(' ', 0).trim(), &fields);
        assert_eq!(split_first.get("quantity"), None);
        assert_eq!(emptied(&split_first), [("quantity", "type")]);
    }

    #[test]
    fn rules_are_equal_only_when_they_share_custom_ops() {
        let rule = Rule::new("amount", "total").via(Cents);
        assert_eq!(rule.clone(), rule);
        assert_ne!(Rule::new("amount", "total").via(Cents), rule);

        let shared: Arc<dyn Op> = Arc::new(Cents);
        let rule = Rule::new("amount", "total").via(Arc::clone(&shared));
        assert_eq!(rule.clone(), rule);
        assert_ne!(Rule::new("amount", "total").via(shared), rule);
    }

    #[test]
    fn custom_op_panic_reaches_the_caller_and_leaves_the_spec_usable() {
        let spec = MapperSpec::builder(order_schema())
            .rule(Rule::new("order_id", "id").via(PanicsOnEmpty))
            .build()
            .expect("valid rule");
        let empty = record(&[("id", "")]);
        assert!(panic::catch_unwind(|| spec.map(&empty).into_owned()).is_err());

        let mapped = spec.map(&record(&[("id", "A-1")]));
        assert_eq!(mapped.get("order_id"), Some(&Value::Str("A-1".into())));
    }

    #[test]
    fn timestamp_tries_formats_in_order_and_keeps_the_offset() {
        let spec = order_spec();
        let cases = [
            (
                "14/Nov/2023:22:13:20 +0900",
                Timestamp::new(1_699_967_600, 0, 9 * 60 * 60),
            ),
            ("2023-11-14 22:13:20", Timestamp::new(1_700_000_000, 0, 0)),
            ("1700000000", Timestamp::new(1_700_000_000, 0, 0)),
            ("2023-11-14T22:13:20Z", None),
            ("2023-02-30 00:00:00", None),
            ("253402300800", None),
        ];
        for (text, expected) in cases {
            let record = record(&[("at", text)]);
            assert_eq!(
                spec.map(&record).get("ordered_at"),
                expected.map(Value::Timestamp).as_ref(),
                "{text:?}"
            );
        }
    }

    #[test]
    fn reference_time_gives_the_nearest_year_to_a_format_without_one() {
        const SYSLOG_TIME: &str = "[month repr:short] [day padding:space] [hour]:[minute]:[second]";
        let spec = |defaults: TimestampDefaults| {
            MapperSpec::builder(order_schema())
                .rule(
                    Rule::new("ordered_at", "at")
                        .timestamp_with([SYSLOG_TIME, LOG_TIME], defaults.clone()),
                )
                .rule(Rule::new("order_id", "at").timestamp_with([SYSLOG_TIME], defaults))
                .build()
                .expect("valid rules")
        };
        let new_year = 1_704_067_200;
        let timestamp = |seconds, offset| Timestamp::new(seconds, 0, offset);
        let cases = [
            (
                TimestampDefaults::new(),
                new_year + 30,
                "Dec 31 23:59:50",
                timestamp(new_year - 10, 0),
            ),
            (
                TimestampDefaults::new(),
                new_year + 30,
                "Jan  1 00:00:20",
                timestamp(new_year + 20, 0),
            ),
            (
                TimestampDefaults::new(),
                new_year - 10,
                "Jan  1 00:00:10",
                timestamp(new_year + 10, 0),
            ),
            (
                TimestampDefaults::new().offset("+09:00"),
                new_year + 30,
                "Jan  1 09:00:20",
                timestamp(new_year + 20, 9 * 60 * 60),
            ),
            (
                TimestampDefaults::new().year(2023),
                new_year + 30,
                "Jan  1 00:00:20",
                timestamp(1_672_531_220, 0),
            ),
            (
                TimestampDefaults::new(),
                1_740_787_200,
                "Feb 29 00:00:00",
                timestamp(1_709_164_800, 0),
            ),
            (
                TimestampDefaults::new(),
                1_900_000_000,
                "14/Nov/2023:22:13:20 +0900",
                timestamp(1_699_967_600, 9 * 60 * 60),
            ),
        ];
        for (defaults, reference, text, expected) in cases {
            let spec = spec(defaults.clone());
            let record = record(&[("at", text)]);
            let context = Context::with_reference(Timestamp::new(reference, 0, 0).expect("valid"));
            let mapped = spec.map_with(&record, &context);
            assert_eq!(
                mapped.get("ordered_at"),
                expected.map(Value::Timestamp).as_ref(),
                "{defaults:?} {text:?}"
            );
            if text.starts_with(char::is_alphabetic) {
                assert!(mapped.get("order_id").is_some(), "{defaults:?} {text:?}");
            }
            assert_eq!(spec.explain_with(&record, &context).0, mapped);
        }
    }

    #[test]
    fn timestamp_defaults_fill_the_year_and_offset_a_format_does_not_read() {
        const SYSLOG_TIME: &str = "[month repr:short] [day padding:space] [hour]:[minute]:[second]";
        let at = |defaults: TimestampDefaults, text: &str| {
            map_with(
                Rule::new("ordered_at", "at").timestamp_with([SYSLOG_TIME, LOG_TIME], defaults),
                &[("at", text)],
            )
            .get("ordered_at")
            .cloned()
        };
        let timestamp = |seconds, offset| Timestamp::new(seconds, 0, offset).map(Value::Timestamp);
        let cases = [
            (TimestampDefaults::new(), "Nov 14 22:13:20", None),
            (
                TimestampDefaults::new().year(2023),
                "Nov 14 22:13:20",
                timestamp(1_700_000_000, 0),
            ),
            (
                TimestampDefaults::new().year(2023).offset("+09:00"),
                "Nov 14 22:13:20",
                timestamp(1_699_967_600, 9 * 60 * 60),
            ),
            (
                TimestampDefaults::new().year(2023).offset("-05:30"),
                "Nov 14 22:13:20",
                timestamp(1_700_019_800, -(5 * 60 * 60 + 30 * 60)),
            ),
            (TimestampDefaults::new().year(2023), "Feb 29 00:00:00", None),
            (
                TimestampDefaults::new().year(2024),
                "Feb 29 00:00:00",
                timestamp(1_709_164_800, 0),
            ),
            (
                TimestampDefaults::new().year(1999).offset("-05:00"),
                "14/Nov/2023:22:13:20 +0900",
                timestamp(1_699_967_600, 9 * 60 * 60),
            ),
        ];
        for (defaults, text, expected) in cases {
            assert_eq!(
                at(defaults.clone(), text),
                expected,
                "{defaults:?} {text:?}"
            );
        }
    }

    #[cfg(feature = "time-zone")]
    #[test]
    fn time_zone_reads_the_offset_of_the_local_time_and_resolves_transitions_compatibly() {
        let at = |zone: &str, text: &str| {
            map_with(
                Rule::new("ordered_at", "at").timestamp_with(
                    [
                        "[year]-[month]-[day] [hour]:[minute]",
                        "[year]-[month]-[day]",
                        "[year]-[month]-[day] [hour]:[minute] [offset_hour]:[offset_minute]",
                    ],
                    TimestampDefaults::new().time_zone(zone),
                ),
                &[("at", text)],
            )
            .get("ordered_at")
            .cloned()
        };
        let timestamp = |seconds, offset| Timestamp::new(seconds, 0, offset).map(Value::Timestamp);
        let cases = [
            (
                "Europe/Berlin",
                "2026-01-15 12:00",
                timestamp(1_768_474_800, 3600),
            ),
            (
                "Europe/Berlin",
                "2026-07-15 12:00",
                timestamp(1_784_109_600, 7200),
            ),
            (
                "Europe/Berlin",
                "2026-03-29 02:30",
                timestamp(1_774_747_800, 7200),
            ),
            (
                "Europe/Berlin",
                "2026-10-25 02:30",
                timestamp(1_792_888_200, 7200),
            ),
            (
                "America/New_York",
                "2026-11-01 01:30",
                timestamp(1_793_511_000, -14400),
            ),
            ("Atlantic/Azores", "2026-03-29", timestamp(1_774_746_000, 0)),
            (
                "Atlantic/Azores",
                "2026-10-25 00:30",
                timestamp(1_792_888_200, 0),
            ),
            (
                "Europe/Berlin",
                "2026-07-15 12:00 +09:00",
                timestamp(1_784_084_400, 9 * 60 * 60),
            ),
        ];
        for (zone, text, expected) in cases {
            assert_eq!(at(zone, text), expected, "{zone} {text:?}");
        }
    }

    #[test]
    fn time_zone_takes_an_exact_database_name_and_no_offset() {
        let build = |defaults| {
            MapperSpec::builder(order_schema())
                .rule(Rule::new("ordered_at", "at").timestamp_with([LOCAL_TIME], defaults))
                .build()
        };
        let rejected = |name: &str| {
            Err(SpecError::InvalidArgument {
                name: "timestamp.time_zone".into(),
                value: name.into(),
            })
        };
        let mut names = vec![
            "europe/berlin",
            "+01:00",
            "GMT+1",
            "Etc/Unknown",
            "Europe/Atlantis",
            "",
        ];
        if cfg!(not(feature = "time-zone")) {
            names.push("Europe/Berlin");
        }
        for name in names {
            assert_eq!(
                build(TimestampDefaults::new().time_zone(name)),
                rejected(name),
                "{name:?}"
            );
        }
        assert_eq!(
            build(
                TimestampDefaults::new()
                    .offset("+01:00")
                    .time_zone("Europe/Berlin")
            ),
            rejected("Europe/Berlin")
        );
        if cfg!(feature = "time-zone") {
            assert!(build(TimestampDefaults::new().time_zone("Europe/Berlin")).is_ok());
        }
    }

    #[test]
    fn finds_formats_that_can_read_two_digits_of_a_year_without_the_century() {
        let cases = [
            ("[day].[month].[year repr:last_two]", true),
            (
                "[year base:iso_week repr:last_two]-W[week_number]-[weekday repr:monday]",
                true,
            ),
            (
                "[year repr:century][year base:iso_week repr:last_two]-W[week_number]-[weekday repr:monday]",
                true,
            ),
            (
                "[optional [[year repr:century]:]][year repr:last_two]-[month]-[day]",
                true,
            ),
            (
                "[first [[year]-[month]-[day]] [[year repr:last_two]-[month]-[day]]]",
                true,
            ),
            (
                "[first [[year repr:century]] [c]][year repr:last_two]",
                true,
            ),
            (
                "[first [[year repr:century]] [[year repr:last_two]]]-[month]-[day]",
                true,
            ),
            ("[day].[month].[year]", false),
            ("[year repr:last_two]/[year]", false),
            (
                "[day].[month].[year repr:century][year repr:last_two]",
                false,
            ),
            ("[year repr:last_two]/[year repr:century]", false),
            (
                "[year base:iso_week repr:century][year base:iso_week repr:last_two]-W[week_number]-[weekday repr:monday]",
                false,
            ),
            ("[optional [[year repr:last_two] ]][year]", false),
            ("[year repr:century]-[month]-[day]", false),
            ("[month]/[day] [hour]:[minute]", false),
            ("\\[year repr:last_two\\]", false),
            ("[first]", false),
            ("[year repr:last_two", false),
        ];
        for (format, expected) in cases {
            assert_eq!(
                crate::has_year_without_century(format),
                expected,
                "{format}"
            );
        }
    }

    #[test]
    fn finds_formats_with_a_name_of_utc_and_no_offset() {
        let cases = [
            ("[year]-[month]-[day]T[hour]:[minute]:[second]Z", true),
            ("[hour]:[minute] UTC", true),
            ("[hour]:[minute] (GMT)", true),
            (
                "[hour]:[minute][first [[offset_hour sign:mandatory]:[offset_minute]] [Z]]",
                true,
            ),
            ("[hour]:[minute][optional [Z]]", true),
            (
                "[first [[hour]:[minute]Z] [[hour]:[minute][offset_hour]]]",
                true,
            ),
            ("[hour]:[minute]", false),
            ("[hour]:[minute] GMT[offset_hour sign:mandatory]", false),
            ("[optional [UTC ]][hour][offset_hour]", false),
            ("[unix_timestamp]Z", false),
            ("Zone [hour]:[minute]", false),
            ("[hour]:[minute]z", false),
            ("[hour]:[minute] KST", false),
            ("[hour", false),
        ];
        for (format, expected) in cases {
            assert_eq!(
                crate::has_utc_name_without_offset(format),
                expected,
                "{format}"
            );
        }
    }

    #[test]
    fn two_digits_of_a_year_without_the_century_give_no_year() {
        const TWO_DIGITS: &str = "[day].[month].[year repr:last_two]";
        const OPTIONAL_CENTURY: &str =
            "[optional [[year repr:century]:]][year repr:last_two]-[month]-[day]";
        const ISO_TWO_DIGITS: &str =
            "[year base:iso_week repr:last_two]-W[week_number]-[weekday repr:monday]";
        const ISO_WEEK: &str = "[year base:iso_week]-W[week_number]-[weekday repr:monday]";
        let december_2026 = Timestamp::new(1_797_638_400, 0, 0);
        let year_1999 = || TimestampDefaults::new().year(1999);
        let cases = [
            (TWO_DIGITS, TimestampDefaults::new(), None, "07.11.26", None),
            (
                TWO_DIGITS,
                year_1999(),
                None,
                "07.11.26",
                Some("1999-11-07T00:00:00Z"),
            ),
            (
                TWO_DIGITS,
                year_1999(),
                None,
                "07.11.99",
                Some("1999-11-07T00:00:00Z"),
            ),
            (
                TWO_DIGITS,
                TimestampDefaults::new(),
                december_2026,
                "07.11.99",
                Some("2026-11-07T00:00:00Z"),
            ),
            (TWO_DIGITS, year_1999(), None, "29.02.24", None),
            (
                TWO_DIGITS,
                TimestampDefaults::new(),
                december_2026,
                "29.02.24",
                None,
            ),
            (
                OPTIONAL_CENTURY,
                TimestampDefaults::new(),
                None,
                "20:26-11-07",
                Some("2026-11-07T00:00:00Z"),
            ),
            (
                OPTIONAL_CENTURY,
                TimestampDefaults::new(),
                None,
                "26-11-07",
                None,
            ),
            (
                OPTIONAL_CENTURY,
                year_1999(),
                None,
                "26-11-07",
                Some("1999-11-07T00:00:00Z"),
            ),
            (
                ISO_TWO_DIGITS,
                TimestampDefaults::new(),
                None,
                "26-W45-6",
                None,
            ),
            (ISO_TWO_DIGITS, year_1999(), None, "26-W45-6", None),
            (
                ISO_TWO_DIGITS,
                TimestampDefaults::new(),
                december_2026,
                "26-W45-6",
                None,
            ),
            (
                ISO_WEEK,
                year_1999(),
                None,
                "2026-W45-6",
                Some("2026-11-07T00:00:00Z"),
            ),
        ];
        for (format, defaults, reference, text, expected) in cases {
            let spec = MapperSpec::builder(order_schema())
                .rule(Rule::new("order_id", "at").timestamp_with([format], defaults.clone()))
                .build()
                .expect("valid rule");
            let context = reference.map_or_else(Context::default, Context::with_reference);
            assert_eq!(
                spec.map_with(&record(&[("at", text)]), &context)
                    .get("order_id"),
                expected
                    .map(|text| Value::Str(Cow::Borrowed(text)))
                    .as_ref(),
                "{format} {defaults:?} {reference:?} {text:?}"
            );
        }
    }

    #[test]
    fn year_read_as_century_and_last_two_digits_is_kept() {
        const CENTURY: &str = "[day].[month].[year repr:century][year repr:last_two]";
        const OPTIONAL_CENTURY: &str =
            "[optional [[year repr:century]:]][year repr:last_two]-[month]-[day]";
        const FIRST_CENTURY: &str = "[first [[year repr:century][year repr:last_two]] [[year repr:last_two]]]-[month]-[day]";
        const ISO_CENTURY: &str = "[year base:iso_week repr:century][year base:iso_week repr:last_two]-W[week_number]-[weekday repr:monday]";
        const CENTURY_OF_THE_WEEK_YEAR: &str =
            "[year base:iso_week repr:century][year repr:last_two]-[month]-[day]";
        let december_2026 = Timestamp::new(1_797_638_400, 0, 0);
        let year_1999 = || TimestampDefaults::new().year(1999);
        let cases = [
            (CENTURY, year_1999(), None, "07.11.2026", "2026-11-07"),
            (CENTURY, year_1999(), None, "29.02.2024", "2024-02-29"),
            (
                CENTURY,
                TimestampDefaults::new(),
                december_2026,
                "07.11.1999",
                "1999-11-07",
            ),
            (
                CENTURY,
                TimestampDefaults::new(),
                december_2026,
                "29.02.2024",
                "2024-02-29",
            ),
            (
                CENTURY,
                TimestampDefaults::new(),
                None,
                "07.11.2026",
                "2026-11-07",
            ),
            (
                OPTIONAL_CENTURY,
                year_1999(),
                None,
                "20:26-11-07",
                "2026-11-07",
            ),
            (
                OPTIONAL_CENTURY,
                year_1999(),
                None,
                "26-11-07",
                "1999-11-07",
            ),
            (FIRST_CENTURY, year_1999(), None, "2026-11-07", "2026-11-07"),
            (FIRST_CENTURY, year_1999(), None, "26-11-07", "1999-11-07"),
            (ISO_CENTURY, year_1999(), None, "2026-W45-6", "2026-11-07"),
            (
                ISO_CENTURY,
                TimestampDefaults::new(),
                december_2026,
                "1999-W44-7",
                "1999-11-07",
            ),
            (
                CENTURY_OF_THE_WEEK_YEAR,
                year_1999(),
                None,
                "2026-11-07",
                "1999-11-07",
            ),
        ];
        for (format, defaults, reference, text, date) in cases {
            let spec = MapperSpec::builder(order_schema())
                .rule(Rule::new("order_id", "at").timestamp_with([format], defaults.clone()))
                .build()
                .expect("valid rule");
            let context = reference.map_or_else(Context::default, Context::with_reference);
            assert_eq!(
                spec.map_with(&record(&[("at", text)]), &context)
                    .get("order_id"),
                Some(&Value::Str(Cow::Owned(format!("{date}T00:00:00Z")))),
                "{format} {defaults:?} {reference:?} {text:?}"
            );
        }
        let absent = [
            (CENTURY, year_1999(), "29.02.2023"),
            (CENTURY, TimestampDefaults::new().year(2024), "29.02.2023"),
        ];
        for (format, defaults, text) in absent {
            let spec = MapperSpec::builder(order_schema())
                .rule(Rule::new("order_id", "at").timestamp_with([format], defaults.clone()))
                .build()
                .expect("valid rule");
            assert_eq!(
                spec.map(&record(&[("at", text)])).get("order_id"),
                None,
                "{format} {defaults:?} {text:?}"
            );
        }
    }

    #[test]
    fn timestamp_reads_a_date_alone_as_the_start_of_the_day() {
        let at = |defaults: TimestampDefaults, text: &str| {
            map_with(
                Rule::new("ordered_at", "at")
                    .timestamp_with(["[year]-[month]-[day]", "[day]/[month]/[year]"], defaults),
                &[("at", text)],
            )
            .get("ordered_at")
            .cloned()
        };
        let timestamp = |seconds, offset| Timestamp::new(seconds, 0, offset).map(Value::Timestamp);
        let cases = [
            (
                TimestampDefaults::new(),
                "2023-11-14",
                timestamp(1_699_920_000, 0),
            ),
            (
                TimestampDefaults::new(),
                "14/11/2023",
                timestamp(1_699_920_000, 0),
            ),
            (
                TimestampDefaults::new().offset("+09:00"),
                "2023-11-14",
                timestamp(1_699_887_600, 9 * 60 * 60),
            ),
            (TimestampDefaults::new(), "2023-02-30", None),
        ];
        for (defaults, text, expected) in cases {
            assert_eq!(
                at(defaults.clone(), text),
                expected,
                "{defaults:?} {text:?}"
            );
        }
    }

    #[test]
    fn coalesce_takes_the_first_present_source_before_ops() {
        let rule = Rule::coalesce("quantity", ["qty", "count", "n"]).trim();

        let mapped = map_with(rule.clone(), &[("n", "4"), ("count", " 3")]);
        assert_eq!(mapped.get("quantity"), Some(&Value::Int(3)));

        let mapped = map_with(rule.clone(), &[("count", "x"), ("n", "4")]);
        assert_eq!(mapped.get("quantity"), None);
        assert_eq!(emptied(&mapped), [("quantity", "type")]);

        let mapped = map_with(rule.fallback("n"), &[("count", "x"), ("n", "4")]);
        assert_eq!(mapped.get("quantity"), Some(&Value::Int(4)));

        let mapped = map_with(Rule::coalesce("quantity", ["qty"]), &[]);
        assert_eq!(mapped.iter().count(), 0);
        assert_eq!(mapped.emptied().count(), 0);
    }

    #[test]
    fn template_writes_its_fields_and_is_absent_when_one_is_missing() {
        let rule = || Rule::template("ordered_at", "{date}T{time}Z");
        let mapped = map_with(rule(), &[("date", "2026-11-18"), ("time", "09:30:00")]);
        assert_eq!(
            mapped.get("ordered_at"),
            Timestamp::new(1_794_994_200, 0, 0)
                .map(Value::Timestamp)
                .as_ref()
        );

        let mapped = map_with(rule(), &[("date", "2026-11-18")]);
        assert_eq!(mapped.iter().count(), 0);
        assert_eq!(mapped.emptied().count(), 0);

        let mapped = map_with(rule(), &[("date", "2026-11-18"), ("time", "")]);
        assert_eq!(emptied(&mapped), [("ordered_at", "type")]);

        let mapped = map_with(
            rule().fallback("at"),
            &[("date", "2026-11-18"), ("at", "2026-11-18T00:00:00Z")],
        );
        assert_eq!(
            mapped.get("ordered_at"),
            Timestamp::new(1_794_960_000, 0, 0)
                .map(Value::Timestamp)
                .as_ref()
        );

        let mapped = map_with(
            Rule::template("order_id", "{{{region}-{number}}}").default("none"),
            &[("region", "EU"), ("number", "7")],
        );
        assert_eq!(
            mapped.get("order_id"),
            Some(&Value::Str(Cow::Borrowed("{EU-7}")))
        );
        let mapped = map_with(
            Rule::template("order_id", "{region}-{number}").default("none"),
            &[("region", "EU")],
        );
        assert_eq!(
            mapped.get("order_id"),
            Some(&Value::Str(Cow::Borrowed("none")))
        );
    }

    #[test]
    fn rejects_a_template_with_an_unclosed_or_lone_brace() {
        for template in ["{date", "{}", "date}", "{a{b}"] {
            assert_eq!(
                MapperSpec::builder(order_schema())
                    .rule(Rule::template("order_id", template))
                    .build(),
                Err(SpecError::InvalidArgument {
                    name: "template".into(),
                    value: template.into(),
                }),
                "{template}"
            );
        }
    }

    #[test]
    fn absent_op_result_falls_back_and_is_emptied_when_nothing_remains() {
        let rule = Rule::new("order_id", "id")
            .empty_as_none()
            .fallback("order_no");

        let mapped = map_with(rule.clone(), &[("id", ""), ("order_no", "B-2")]);
        assert_eq!(mapped.get("order_id"), Some(&Value::Str("B-2".into())));
        assert_eq!(mapped.emptied().count(), 0);

        let mapped = map_with(rule, &[("id", ""), ("order_no", "")]);
        assert_eq!(mapped.get("order_id"), None);
        assert_eq!(emptied(&mapped), [("order_id", "empty_as_none")]);
    }

    #[test]
    fn fallback_is_read_when_the_primary_source_yields_no_value() {
        let spec = order_spec();

        let missing = record(&[("order_no", "B-2"), ("count", "3")]);
        let mapped = spec.map(&missing);
        assert_eq!(mapped.get("order_id"), Some(&Value::Str("B-2".into())));
        assert_eq!(mapped.get("quantity"), Some(&Value::Int(3)));

        let unconvertible = record(&[("qty", "three"), ("count", "3")]);
        let mapped = spec.map(&unconvertible);
        assert_eq!(mapped.get("quantity"), Some(&Value::Int(3)));
        assert_eq!(mapped.emptied().count(), 0);

        let empty = record(&[("id", ""), ("order_no", "B-2")]);
        assert_eq!(
            spec.map(&empty).get("order_id"),
            Some(&Value::Str("".into()))
        );

        let both_unconvertible = record(&[("qty", "three"), ("count", "3.0")]);
        let mapped = spec.map(&both_unconvertible);
        assert_eq!(mapped.get("quantity"), None);
        assert_eq!(emptied(&mapped), [("quantity", "type")]);
    }

    #[test]
    fn an_emptied_field_names_the_op_or_the_conversion_without_a_value() {
        let day = || Rule::new("ordered_at", "raw").timestamp(["[year]-[month]-[day]"]);
        for (rule, text, by) in [
            (
                Rule::new("quantity", "raw").extract(r"a=(\S+)"),
                "b=1",
                "extract",
            ),
            (
                Rule::new("quantity", "raw").extract(r"a=(\S+)"),
                "a=x",
                "type",
            ),
            (
                Rule::new("quantity", "raw").trim().split(' ', 1),
                "1",
                "split",
            ),
            (
                Rule::new("quantity", "raw").lookup([("a", "1")]),
                "b",
                "lookup",
            ),
            (Rule::new("quantity", "raw").via(Reject), "1", "reject"),
            (Rule::template("quantity", "{raw} pieces"), "1", "type"),
            (
                Rule::new("order_id", "raw").empty_as_none(),
                "",
                "empty_as_none",
            ),
            (day(), "today", "timestamp"),
            (day().trim(), "today", "timestamp"),
            (Rule::new("ordered_at", "raw"), "today", "type"),
            (
                Rule::new("quantity", "raw").fallback("raw").extract("(b)"),
                "a",
                "extract",
            ),
        ] {
            let mapped = map_with(rule.clone(), &[("raw", text)]);
            let found: Vec<_> = mapped.emptied().map(EmptiedField::by).collect();
            assert_eq!(found, [by], "{rule:?} on {text:?}");
        }
    }

    fn quantity_candidates() -> Rule {
        let candidates = [
            Candidate::new("note").extract(r"qty=(\S+)"),
            Candidate::new("note").extract(r"(\S+) pieces"),
            Candidate::template("{tens}{ones}"),
        ];
        Rule::candidates("quantity", candidates).trim()
    }

    #[test]
    fn a_candidate_rejected_by_an_op_or_the_conversion_leaves_the_field_to_the_next() {
        for (fields, expected, by) in [
            (&[("note", "qty=3, or more")][..], None, Some("extract")),
            (&[("note", "qty=3 or 4 pieces")][..], Some(3), None),
            (&[("note", "qty=three, 4 pieces")][..], Some(4), None),
            (
                &[("note", "none"), ("tens", "1"), ("ones", "2 ")][..],
                Some(12),
                None,
            ),
            (
                &[("note", "none"), ("tens", "1"), ("ones", "x")][..],
                None,
                Some("type"),
            ),
            (&[("note", "qty=three")][..], None, Some("extract")),
            (&[("tens", "1"), ("ones", "2")][..], Some(12), None),
            (
                &[("note", "none"), ("tens", "1")][..],
                None,
                Some("extract"),
            ),
            (&[("tens", "1")][..], None, None),
        ] {
            let mapped = map_with(quantity_candidates(), fields);
            let quantity = expected.map(Value::Int);
            assert_eq!(mapped.get("quantity"), quantity.as_ref(), "{fields:?}");
            let expected: Vec<_> = by.map(|by| ("quantity", by)).into_iter().collect();
            assert_eq!(emptied(&mapped), expected, "{fields:?}");
        }
    }

    #[test]
    fn default_applies_when_no_candidate_reads_a_text() {
        let rule = || quantity_candidates().default("1");
        let mapped = map_with(rule(), &[("tens", "1")]);
        assert_eq!(mapped.get("quantity"), Some(&Value::Int(1)));
        let mapped = map_with(rule(), &[("note", "none")]);
        assert_eq!(mapped.get("quantity"), None);
        assert_eq!(emptied(&mapped), [("quantity", "extract")]);
        let mapped = map_with(rule().fallback("n"), &[("note", "none"), ("n", "7")]);
        assert_eq!(mapped.get("quantity"), Some(&Value::Int(7)));
    }

    #[test]
    fn candidates_of_a_list_field_split_on_their_own_or_with_the_rule() {
        let schema = || {
            OutputSchema::builder("order", 1)
                .field(Field::new("counts", Type::Int).list())
                .build()
                .expect("valid schema")
        };
        let map = |rule: Rule, fields: &[(&'static str, &'static str)]| {
            let spec = MapperSpec::builder(schema()).rule(rule).build();
            let mapped = spec.expect("valid rule").map(&record(fields)).into_owned();
            let emptied: Vec<String> = mapped
                .emptied()
                .map(|field| field.name().to_owned())
                .collect();
            (mapped.get("counts").cloned(), emptied)
        };
        let list =
            |items: &[i64]| Some(Value::List(items.iter().map(|&n| Value::Int(n)).collect()));
        let own = || {
            let candidates = [
                Candidate::new("a").extract(r"\[(.*)\]").split_all(','),
                Candidate::new("b"),
            ];
            Rule::candidates("counts", candidates).trim()
        };
        assert_eq!(map(own(), &[("a", "[1, 2]")]), (list(&[1, 2]), vec![]));
        assert_eq!(
            map(own(), &[("a", "[1, x]")]),
            (list(&[1]), vec!["counts[1]".to_owned()])
        );
        assert_eq!(
            map(own(), &[("a", "1, 2"), ("b", " 5 ")]),
            (list(&[5]), vec![])
        );

        let shared = Rule::candidates(
            "counts",
            [
                Candidate::new("a").extract(r"\[(.*)\]"),
                Candidate::new("b"),
            ],
        );
        let shared = shared.split_all(',').trim();
        assert_eq!(
            map(shared, &[("a", "1, 2"), ("b", "5, 6")]),
            (list(&[5, 6]), vec![])
        );

        for (rule, field) in [
            (own().split_all(';'), schema()),
            (
                Rule::candidates("quantity", [Candidate::new("a").split_all(',')]),
                order_schema(),
            ),
        ] {
            assert_eq!(
                MapperSpec::builder(field).rule(rule).build(),
                Err(SpecError::InvalidArgument {
                    name: "split.index".into(),
                    value: String::new(),
                })
            );
        }
    }

    #[test]
    fn rejects_a_rule_without_candidates_and_an_invalid_candidate() {
        let build = |candidates: Vec<Candidate>| {
            MapperSpec::builder(order_schema())
                .rule(Rule::candidates("quantity", candidates))
                .build()
        };
        let argument = |name: &str, value: &str| {
            Err(SpecError::InvalidArgument {
                name: name.into(),
                value: value.into(),
            })
        };
        assert_eq!(build(vec![]), argument("candidates", ""));
        let template = Candidate::template("{a");
        assert_eq!(
            build(vec![Candidate::new("a"), template]),
            argument("template", "{a")
        );
        assert!(build(vec![Candidate::new("a").extract("a")]).is_err());
    }

    #[test]
    fn explain_records_each_candidate_tried_in_order() {
        let spec = MapperSpec::builder(order_schema())
            .rule(quantity_candidates())
            .explicit_rules()
            .build()
            .expect("valid rule");
        let record = record(&[("note", "qty=three 4 pieces")]);

        let (mapped, explain) = spec.explain(&record);

        assert_eq!(mapped, spec.map(&record));
        let note = || ExplainSource::Field(Cow::Borrowed("note"));
        let text = Some("qty=three 4 pieces");
        assert_eq!(
            explain.field("quantity"),
            Some(&explained_field(
                "quantity",
                [
                    explained(
                        note(),
                        text,
                        &[("extract", Some("three")), ("trim", Some("three"))],
                        None,
                    ),
                    explained(
                        note(),
                        text,
                        &[("extract", Some("4")), ("trim", Some("4"))],
                        Some(Value::Int(4)),
                    ),
                ],
            ))
        );
    }

    #[test]
    fn explicit_rules_leave_fields_without_a_rule_absent() {
        let fields = [("order_id", "A-1"), ("quantity", "3"), ("paid", "true")];
        let builder =
            || MapperSpec::builder(order_schema()).rule(Rule::new("quantity", "quantity").trim());

        let implicit = builder().build().expect("valid rule");
        let mapped = implicit.map(&record(&fields));
        assert_eq!(mapped.get("order_id"), Some(&Value::Str("A-1".into())));
        assert_eq!(mapped.get("paid"), Some(&Value::Bool(true)));

        let explicit = builder().explicit_rules().build().expect("valid rule");
        let record = record(&fields);
        let (mapped, explain) = explicit.explain(&record);
        assert_eq!(mapped, explicit.map(&record));
        assert_eq!(
            mapped.iter().collect::<Vec<_>>(),
            [("quantity", &Value::Int(3))]
        );
        assert_eq!(mapped.emptied().count(), 0);
        let reads: Vec<_> = explain
            .fields()
            .iter()
            .map(|field| (field.name(), field.reads().len()))
            .collect();
        assert_eq!(
            reads,
            [
                ("order_id", 0),
                ("quantity", 1),
                ("amount", 0),
                ("paid", 0),
                ("ordered_at", 0),
            ]
        );
    }

    #[test]
    fn rejects_invalid_or_empty_op_arguments() {
        let empty: [&str; 0] = [];
        let cases = [
            (
                Rule::new("ordered_at", "at").timestamp([LOCAL_TIME, "[year"]),
                "timestamp.formats",
                "[year",
            ),
            (
                Rule::new("ordered_at", "at").timestamp(empty),
                "timestamp.formats",
                "",
            ),
            (
                Rule::new("ordered_at", "at")
                    .timestamp_with([LOCAL_TIME], TimestampDefaults::new().year(10_000)),
                "timestamp.year",
                "10000",
            ),
            (
                Rule::new("ordered_at", "at")
                    .timestamp_with([LOCAL_TIME], TimestampDefaults::new().offset("09:00")),
                "timestamp.offset",
                "09:00",
            ),
            (
                Rule::new("ordered_at", "at")
                    .timestamp_with([LOCAL_TIME], TimestampDefaults::new().offset("+24:00")),
                "timestamp.offset",
                "+24:00",
            ),
            (Rule::coalesce("quantity", empty), "coalesce.from", ""),
            (
                Rule::new("order_id", "raw").replace("a*", "x"),
                "replace.pattern",
                "a*",
            ),
            (
                Rule::new("order_id", "raw").replace(r"\b", "x"),
                "replace.pattern",
                r"\b",
            ),
            (
                Rule::new("order_id", "raw").replace("(a)", "$1"),
                "replace.with",
                "$1",
            ),
            (
                Rule::new("order_id", "raw").replace("(a)", "${2}"),
                "replace.with",
                "${2}",
            ),
            (
                Rule::new("order_id", "raw").replace("(a)", "${name}"),
                "replace.with",
                "${name}",
            ),
            (
                Rule::new("order_id", "raw").replace("(a)", "${1"),
                "replace.with",
                "${1",
            ),
            (
                Rule::new("order_id", "raw").replace("(a)", "a$"),
                "replace.with",
                "a$",
            ),
            (
                Rule::new("order_id", "raw").replace("(a)", "${}"),
                "replace.with",
                "${}",
            ),
            (
                Rule::new("order_id", "raw").classify([("", ""); 0]),
                "classify.rules",
                "",
            ),
        ];
        for (rule, name, value) in cases {
            let result = MapperSpec::builder(order_schema()).rule(rule).build();
            assert_eq!(
                result,
                Err(SpecError::InvalidArgument {
                    name: name.into(),
                    value: value.into(),
                })
            );
        }
    }

    #[test]
    fn shared_spec_maps_and_explains_the_same_from_several_threads() {
        let spec = order_spec();
        let records: Vec<_> = (0..64)
            .map(|i| {
                let quantity = if i % 3 == 0 {
                    "x".into()
                } else {
                    format!(" {i} ")
                };
                let mut record = FieldRecord::new();
                record.insert("id", format!("A-{i}"));
                record.insert("qty", quantity);
                record.insert("total", format!("${i}.5"));
                record.insert("paid", if i % 2 == 0 { "true" } else { "false" });
                record.insert("at", (1_700_000_000 + i).to_string());
                record
            })
            .collect();
        let run = || {
            records
                .iter()
                .map(|r| (spec.map(r), spec.explain(r)))
                .collect::<Vec<_>>()
        };
        let expected = run();
        for (mapped, (explained, _)) in &expected {
            assert_eq!(explained, mapped);
        }

        thread::scope(|scope| {
            let handles: Vec<_> = (0..4).map(|_| scope.spawn(run)).collect();
            for handle in handles {
                assert_eq!(handle.join().expect("thread finished"), expected);
            }
        });
    }

    fn payment_spec() -> MapperSpec {
        MapperSpec::builder(order_schema())
            .rule(Rule::new("order_id", "id"))
            .rule(Rule::new("amount", "refunded").when(Condition::equals("kind", "refund")))
            .rule(
                Rule::new("amount", "charged")
                    .when(Condition::one_of("kind", ["charge", "capture"])),
            )
            .rule(Rule::constant("amount", "0").when(Condition::matches("kind", "^void")))
            .rule(Rule::new("quantity", "qty").when(Condition::exists("sku")))
            .rule(Rule::constant("quantity", "1").when(Condition::absent("qty")))
            .rule(Rule::new("paid", "settled").when(Condition::equals("kind", "charge")))
            .rule(Rule::constant("paid", "false"))
            .build()
            .expect("valid rules")
    }

    #[test]
    fn a_field_takes_the_first_rule_whose_condition_holds() {
        let spec = payment_spec();
        type Case<'c> = (&'c [(&'c str, &'c str)], Option<f64>, Option<i64>, bool);
        let cases: [Case<'_>; 6] = [
            (
                &[("kind", "refund"), ("refunded", "5.5"), ("charged", "9")],
                Some(5.5),
                Some(1),
                false,
            ),
            (
                &[("kind", "capture"), ("charged", "9"), ("qty", "2")],
                Some(9.0),
                None,
                false,
            ),
            (
                &[("kind", "voided"), ("sku", "S-1"), ("qty", "3")],
                Some(0.0),
                Some(3),
                false,
            ),
            (
                &[("kind", "charge"), ("settled", "true"), ("sku", "")],
                None,
                None,
                true,
            ),
            (
                &[("kind", "Refund"), ("refunded", "5.5")],
                None,
                Some(1),
                false,
            ),
            (&[("refunded", "5.5"), ("qty", "4")], None, None, false),
        ];
        for (fields, amount, quantity, paid) in cases {
            let mapped = spec.map(&record(fields));
            assert_eq!(
                mapped.get("amount"),
                amount.map(Value::Float).as_ref(),
                "{fields:?}"
            );
            assert_eq!(
                mapped.get("quantity"),
                quantity.map(Value::Int).as_ref(),
                "{fields:?}"
            );
            assert_eq!(mapped.get("paid"), Some(&Value::Bool(paid)), "{fields:?}");
            assert_eq!(mapped.emptied().count(), 0, "{fields:?}");
        }
    }

    #[test]
    fn a_rule_that_applies_ends_the_choice_even_without_a_value() {
        let spec = payment_spec();
        let mapped = spec.map(&record(&[("kind", "refund"), ("refunded", "x")]));
        assert_eq!(mapped.get("amount"), None);
        assert_eq!(emptied(&mapped), [("amount", "type")]);

        let mapped = spec.map(&record(&[("kind", "charge"), ("charged", "9")]));
        assert_eq!(mapped.get("amount"), Some(&Value::Float(9.0)));
        assert_eq!(mapped.get("paid"), None);
        assert_eq!(mapped.emptied().count(), 0);
    }

    #[test]
    fn conditions_test_lists_only_for_presence() {
        let spec = MapperSpec::builder(order_schema())
            .rule(Rule::constant("order_id", "listed").when(Condition::exists("tags")))
            .rule(Rule::constant("quantity", "1").when(Condition::absent("tags")))
            .rule(Rule::constant("amount", "1").when(Condition::matches("tags", "")))
            .build()
            .expect("valid rules");
        let mut record = FieldRecord::new();
        record.insert_list("tags", vec!["gift".into()]);
        let mapped = spec.map(&record);
        assert_eq!(mapped.get("order_id"), Some(&Value::Str("listed".into())));
        assert_eq!(mapped.get("quantity"), None);
        assert_eq!(mapped.get("amount"), None);
    }

    #[test]
    fn conditions_are_checked_when_the_spec_is_built() {
        let build = |rules: Vec<Rule>| {
            rules
                .into_iter()
                .fold(MapperSpec::builder(order_schema()), |builder, rule| {
                    builder.rule(rule)
                })
                .build()
        };
        assert_eq!(
            build(vec![
                Rule::new("amount", "a").when(Condition::exists("a")),
                Rule::new("amount", "b"),
                Rule::new("amount", "c").when(Condition::exists("c")),
            ]),
            Err(SpecError::DuplicateRule("amount".into()))
        );
        assert_eq!(
            build(vec![
                Rule::new("amount", "a").when(Condition::one_of("kind", [""; 0]))
            ]),
            Err(SpecError::InvalidArgument {
                name: "when.in".into(),
                value: String::new(),
            })
        );
        assert!(matches!(
            build(vec![Rule::new("amount", "a").when(Condition::matches("kind", "("))]),
            Err(SpecError::InvalidPattern { name, pattern, .. })
                if name == "when.matches" && pattern == "("
        ));
        assert!(matches!(
            build(vec![
                Rule::new("amount", "a").when(Condition::matches("kind", "(?=refund)"))
            ]),
            Err(SpecError::InvalidPattern { name, .. }) if name == "when.matches"
        ));
    }

    #[test]
    fn a_backtracking_condition_holds_within_its_steps() {
        let spec = |steps| {
            MapperSpec::builder(order_schema())
                .backtrack_steps(steps)
                .rule(
                    Rule::constant("order_id", "refund")
                        .when(Condition::matches("kind", "^(?!charge)(a+)+$")),
                )
                .build()
                .expect("valid rule")
        };
        let short = record(&[("kind", "aaa")]);
        assert_eq!(
            spec(1_000).map(&short).get("order_id"),
            Some(&Value::Str("refund".into()))
        );
        let long = "a".repeat(40) + "b";
        let slow = record(&[("kind", &long)]);
        assert_eq!(spec(1_000).map(&slow).get("order_id"), None);
    }

    fn applies(condition: Condition, fields: &[(&str, &str)]) -> bool {
        let spec = MapperSpec::builder(order_schema())
            .rule(Rule::constant("paid", "true").when(condition))
            .build()
            .expect("valid condition");
        spec.map(&record(fields)).get("paid").is_some()
    }

    #[test]
    fn numbers_compare_as_the_condition_says() {
        use Comparison::{Greater, GreaterOrEqual, Less, LessOrEqual};
        for (text, number, holds) in [
            // greater, greater or equal, less, less or equal
            ("91", "90", [true, true, false, false]),
            ("90", "90", [false, true, false, true]),
            ("90.0", "90", [false, true, false, true]),
            ("9e1", "90", [false, true, false, true]),
            ("89.9", "90", [false, false, true, true]),
            ("-5", "-4.5", [false, false, true, true]),
            ("+007", "7", [false, true, false, true]),
            ("-0.0", "0", [false, true, false, true]),
            (
                "9007199254740993",
                "9007199254740992",
                [true, true, false, false],
            ),
            (
                "9223372036854775808",
                "9223372036854775807",
                [false, true, false, true],
            ),
            ("93%", "90", [false; 4]),
            (" 91", "90", [false; 4]),
            ("1,024", "90", [false; 4]),
            ("", "90", [false; 4]),
            ("inf", "90", [false; 4]),
            ("nan", "90", [false; 4]),
            ("1e999", "90", [false; 4]),
        ] {
            let comparisons = [Greater, GreaterOrEqual, Less, LessOrEqual];
            for (comparison, holds) in comparisons.into_iter().zip(holds) {
                assert_eq!(
                    applies(
                        Condition::compare("load", comparison, number),
                        &[("load", text)]
                    ),
                    holds,
                    "{text} {} {number}",
                    comparison.key()
                );
            }
        }
        assert!(!applies(Condition::compare("load", Less, "1"), &[]));
    }

    #[test]
    fn all_and_any_combine_conditions() {
        let condition = Condition::all([
            Condition::equals("kind", "charge"),
            Condition::any([
                Condition::compare("total", Comparison::Greater, "1000"),
                Condition::one_of("region", ["KR", "JP"]),
                Condition::absent("total"),
            ]),
        ]);
        for (fields, holds) in [
            (&[("kind", "charge"), ("total", "1000.5")][..], true),
            (
                &[("kind", "charge"), ("total", "9"), ("region", "JP")],
                true,
            ),
            (
                &[("kind", "charge"), ("total", "9"), ("region", "US")],
                false,
            ),
            (&[("kind", "charge")], true),
            (&[("kind", "refund"), ("total", "5000")], false),
            (&[], false),
        ] {
            assert_eq!(applies(condition.clone(), fields), holds, "{fields:?}");
        }
    }

    #[test]
    fn conditions_test_the_text_after_their_ops() {
        let usage = Condition::compare("note", Comparison::Greater, "90")
            .with_ops(Ops::new().extract("cpu ([0-9.]+)%"));
        for (note, holds) in [
            ("cpu 93.5% on web-01", true),
            ("cpu 12% on web-01", false),
            ("cpu 1.2.3%", false),
            ("memory 99%", false),
        ] {
            assert_eq!(applies(usage.clone(), &[("note", note)]), holds, "{note}");
        }
        let paid = Condition::equals("state", "paid").with_ops(Ops::new().trim().lowercase());
        assert!(applies(paid, &[("state", " PAID ")]));
        let custom = Condition::equals("ref", "A-1").with_ops(Ops::new().via(StripPrefix('#')));
        assert!(applies(custom, &[("ref", "#A-1")]));
    }

    #[test]
    fn extracts_of_conditions_and_rules_keep_their_own_buffers() {
        let code = |text: &str, pattern: &str| {
            Condition::equals("raw", text).with_ops(Ops::new().extract(pattern))
        };
        let spec = MapperSpec::builder(order_schema())
            .rule(
                Rule::new("order_id", "raw")
                    .extract("(b)=")
                    .when(Condition::all([code("1", "a=(.)"), code("1", "x|b=(.)|y")])),
            )
            .rule(
                Rule::new("order_id", "raw")
                    .extract("(?:a)=(.)")
                    .when(code("2", "(?:x|y|b)=(.)")),
            )
            .build()
            .expect("valid rules");
        let mut scratch = spec.scratch();
        assert_eq!(scratch.locations.len(), 5);
        let record = record(&[("raw", "a=1 b=2")]);
        let mapped = spec.map_with_scratch(&record, &Context::default(), &mut scratch);
        assert_eq!(mapped.get("order_id"), Some(&Value::Str("1".into())));
        assert_eq!(mapped, spec.map(&record));
    }

    #[test]
    fn conditions_that_cannot_be_tested_fail_the_build() {
        let exists = || Condition::exists("kind");
        for (condition, name, value) in [
            (Condition::all([]), "when.all", ""),
            (Condition::any([]), "when.any", ""),
            (
                Condition::all([exists(), Condition::any([])]),
                "when.any",
                "",
            ),
            (
                Condition::compare("load", Comparison::LessOrEqual, "90%"),
                "when.lte",
                "90%",
            ),
            (exists().with_ops(Ops::new().trim()), "when.via", ""),
            (
                Condition::all([exists()]).with_ops(Ops::new().trim()),
                "when.via",
                "",
            ),
            (
                Condition::equals("kind", "a").with_ops(Ops::new().split_all(',')),
                "split.index",
                "",
            ),
        ] {
            assert_eq!(
                MapperSpec::builder(order_schema())
                    .rule(Rule::constant("paid", "true").when(condition))
                    .build(),
                Err(SpecError::InvalidArgument {
                    name: name.into(),
                    value: value.into(),
                })
            );
        }
    }

    #[test]
    fn explain_records_the_tests_made_and_their_steps() {
        let spec = MapperSpec::builder(order_schema())
            .rule(Rule::constant("paid", "true").when(Condition::all([
                Condition::equals("state", "paid").with_ops(Ops::new().trim()),
                Condition::exists("total"),
            ])))
            .rule(Rule::constant("paid", "false").when(Condition::any([
                Condition::equals("state", " open "),
                Condition::exists("state"),
            ])))
            .build()
            .expect("valid rules");
        let record = record(&[("state", " open ")]);
        let (_, explain) = spec.explain(&record);
        let field = explain.field("paid").expect("explained field");
        let tests: Vec<_> = field
            .conditions()
            .iter()
            .map(|c| {
                let steps: Vec<_> = c.steps().iter().map(|s| (s.op(), s.output())).collect();
                (c.rule(), c.field(), steps, c.holds())
            })
            .collect();
        assert_eq!(
            tests,
            [
                (0, Some("state"), vec![("trim", Some("open"))], false),
                (1, Some("state"), vec![], true),
            ]
        );
        assert!(field.reads()[0].steps().is_empty());
        assert_eq!(explain.clone().into_owned(), explain);
    }

    #[test]
    fn explain_records_the_condition_of_each_rule_tried() {
        let spec = payment_spec();
        let record = record(&[("kind", "capture"), ("charged", "9")]);
        let (mapped, explain) = spec.explain(&record);
        assert_eq!(mapped, spec.map(&record));

        let conditions = |name: &str| -> Vec<_> {
            let field = explain.field(name).expect("explained field");
            field
                .conditions()
                .iter()
                .map(|condition| {
                    let field = condition.field().expect("condition on a field");
                    (field, condition.text(), condition.holds())
                })
                .collect()
        };
        assert_eq!(
            conditions("amount"),
            [
                ("kind", Some("capture"), false),
                ("kind", Some("capture"), true)
            ]
        );
        assert_eq!(
            conditions("quantity"),
            [("sku", None, false), ("qty", None, true)]
        );
        assert_eq!(conditions("paid"), [("kind", Some("capture"), false)]);
        assert!(conditions("order_id").is_empty());

        let reads = |name: &str| -> Vec<_> {
            let field = explain.field(name).expect("explained field");
            field.reads().iter().map(ExplainRead::source).collect()
        };
        assert_eq!(reads("amount"), [&ExplainSource::Field("charged".into())]);
        assert_eq!(reads("paid"), [&ExplainSource::Constant]);
        assert_eq!(explain.clone().into_owned(), explain);
    }

    #[derive(Default)]
    struct Events(Vec<String>);

    impl<'a> Recorder<'a> for Events {
        fn classifier(&mut self) {
            self.0.push("classifier".to_owned());
        }

        fn classified(&mut self, rule: Option<usize>, values: &'a [(String, String)]) {
            self.0.push(format!("classified {rule:?} {values:?}"));
        }

        fn field(&mut self, name: &'a str) {
            self.0.push(format!("field {name}"));
        }

        fn condition(&mut self, rule: usize, field: &'a str, text: Option<&Cow<'a, str>>) {
            self.0.push(format!("condition {rule} {field} {text:?}"));
        }

        fn tested(&mut self, holds: bool) {
            self.0.push(format!("tested {holds}"));
        }

        fn read(&mut self, field: &'a str, text: Option<&Cow<'a, str>>) {
            self.0.push(format!("read {field} {text:?}"));
        }

        fn constant(&mut self, value: &'a str) {
            self.0.push(format!("constant {value:?}"));
        }

        fn template(&mut self, template: &'a str, text: &Cow<'a, str>) {
            self.0.push(format!("template {template:?} {text:?}"));
        }

        fn items(&mut self, field: &'a str) {
            self.0.push(format!("items {field}"));
        }

        fn element(&mut self, index: usize, text: &Cow<'a, str>) {
            self.0.push(format!("element {index} {text:?}"));
        }

        fn step(&mut self, op: &'a CompiledOp, output: Option<&Cow<'a, str>>) {
            self.0.push(format!("step {} {output:?}", op.name()));
        }

        fn coerced(&mut self, value: Option<&Value<'a>>) {
            self.0.push(format!("coerced {value:?}"));
        }

        fn condition_expression(&mut self, rule: usize, text: &'a str) {
            self.0.push(format!("condition {rule} {text:?}"));
        }

        fn expression(&mut self, text: &'a str) {
            self.0.push(format!("expression {text:?}"));
        }

        fn called(&mut self, function: &'static str, value: Option<&Value<'a>>) {
            self.0.push(format!("called {function} {value:?}"));
        }

        fn result(&mut self, value: &Value<'a>) {
            self.0.push(format!("result {value:?}"));
        }

        fn evaluated(&mut self, value: Option<&Value<'a>>) {
            self.0.push(format!("evaluated {value:?}"));
        }
    }

    #[test]
    fn recorder_receives_reads_ops_and_conversions_in_order() {
        let schema = OutputSchema::builder("order", 1)
            .field(Field::new("quantity", Type::Int))
            .field(Field::new("order_id", Type::String))
            .build()
            .expect("valid schema");
        let spec = MapperSpec::builder(schema)
            .rule(
                Rule::coalesce("quantity", ["qty", "count"])
                    .trim()
                    .split(' ', 0)
                    .fallback("n"),
            )
            .rule(Rule::constant("order_id", "").empty_as_none())
            .build()
            .expect("valid rules");
        let record = record(&[("count", " x pcs"), ("n", "4")]);

        let mut events = Events::default();
        let mapped = spec.run(
            &record,
            &Context::default(),
            &mut events,
            &mut MapScratch::default(),
        );

        assert_eq!(mapped, spec.map(&record));
        assert_eq!(
            events.0,
            [
                "field quantity",
                "read qty None",
                r#"read count Some(" x pcs")"#,
                r#"step trim Some("x pcs")"#,
                r#"step split Some("x")"#,
                "coerced None",
                r#"read n Some("4")"#,
                r#"step trim Some("4")"#,
                r#"step split Some("4")"#,
                "coerced Some(Int(4))",
                "field order_id",
                r#"constant """#,
                "step empty_as_none None",
            ]
        );
    }

    fn explained<'a>(
        source: ExplainSource<'a>,
        text: Option<&'a str>,
        steps: &[(&'a str, Option<&'a str>)],
        value: Option<Value<'a>>,
    ) -> ExplainRead<'a> {
        let mut read = ExplainRead::new(source, text.map(Cow::Borrowed));
        for &(op, output) in steps {
            read.push(ExplainStep::new(op, output.map(Cow::Borrowed)));
        }
        if let Some(value) = value {
            read.set_value(value);
        }
        read
    }

    fn explained_field<'a>(
        name: &'a str,
        reads: impl IntoIterator<Item = ExplainRead<'a>>,
    ) -> ExplainField<'a> {
        let mut field = ExplainField::new(name);
        for read in reads {
            field.push(read);
        }
        field
    }

    #[test]
    fn explain_records_reads_op_outputs_and_conversions() {
        let schema = OutputSchema::builder("order", 3)
            .field(Field::new("quantity", Type::Int))
            .field(Field::new("amount", Type::Float))
            .field(Field::new("currency", Type::String))
            .field(Field::new("paid", Type::Bool))
            .build()
            .expect("valid schema");
        let spec = MapperSpec::builder(schema)
            .rule(
                Rule::coalesce("quantity", ["qty", "count"])
                    .trim()
                    .split(' ', 0)
                    .fallback("n"),
            )
            .rule(
                Rule::new("amount", "total")
                    .via(Arc::new(Cents) as Arc<dyn Op>)
                    .fallback("subtotal"),
            )
            .rule(Rule::constant("currency", "usd").lookup([("usd", "USD")]))
            .build()
            .expect("valid rules");
        let record = record(&[
            ("count", " x pcs"),
            ("n", "4"),
            ("total", "12.50"),
            ("paid", "yes"),
        ]);

        let (mapped, explain) = spec.explain(&record);

        assert_eq!(mapped, spec.map(&record));
        assert_eq!((explain.schema(), explain.version()), ("order", 3));
        let field = |name| ExplainSource::Field(Cow::Borrowed(name));
        assert_eq!(
            explain.fields(),
            [
                explained_field(
                    "quantity",
                    [
                        explained(field("qty"), None, &[], None),
                        explained(
                            field("count"),
                            Some(" x pcs"),
                            &[("trim", Some("x pcs")), ("split", Some("x"))],
                            None,
                        ),
                        explained(
                            field("n"),
                            Some("4"),
                            &[("trim", Some("4")), ("split", Some("4"))],
                            Some(Value::Int(4)),
                        ),
                    ],
                ),
                explained_field(
                    "amount",
                    [
                        explained(field("total"), Some("12.50"), &[("cents", None)], None),
                        explained(field("subtotal"), None, &[], None),
                    ],
                ),
                explained_field(
                    "currency",
                    [explained(
                        ExplainSource::Constant,
                        Some("usd"),
                        &[("lookup", Some("USD"))],
                        Some(Value::Str("USD".into())),
                    )],
                ),
                explained_field("paid", [explained(field("paid"), Some("yes"), &[], None)],),
            ]
        );
    }

    #[test]
    fn default_applies_only_when_no_source_text_is_read() {
        let schema = OutputSchema::builder("event", 1)
            .field(Field::new("outcome", Type::String))
            .field(Field::new("attempts", Type::Int))
            .build()
            .expect("valid schema");
        let spec = MapperSpec::builder(schema)
            .rule(
                Rule::new("outcome", "error")
                    .lookup_with([("", "unused")], Unmatched::Value("failure".into()))
                    .default("success"),
            )
            .rule(
                Rule::new("attempts", "tries")
                    .fallback("retries")
                    .extract(r"^(\d+)$")
                    .default("0"),
            )
            .build()
            .expect("valid rules");
        let cases = [
            (vec![], Some("success"), Some(0), vec![]),
            (
                vec![("error", "AccessDenied"), ("retries", "3")],
                Some("failure"),
                Some(3),
                vec![],
            ),
            (
                vec![("tries", "x")],
                Some("success"),
                None,
                vec![("attempts", "extract")],
            ),
        ];
        for (fields, outcome, attempts, expected) in cases {
            let mapped = spec.map(&record(&fields));
            assert_eq!(
                mapped.get("outcome"),
                outcome.map(|text| Value::Str(text.into())).as_ref(),
                "{fields:?}"
            );
            assert_eq!(
                mapped.get("attempts"),
                attempts.map(Value::Int).as_ref(),
                "{fields:?}"
            );
            assert_eq!(emptied(&mapped), expected, "{fields:?}");
        }
    }

    #[test]
    fn rejects_a_default_that_does_not_convert_to_the_field_type() {
        let result = MapperSpec::builder(order_schema())
            .rule(Rule::new("quantity", "qty").default("one"))
            .build();
        assert_eq!(
            result,
            Err(SpecError::InvalidArgument {
                name: "default".into(),
                value: "one".into(),
            })
        );
    }

    #[test]
    fn explain_records_the_fields_of_a_template_and_the_text_it_writes() {
        let spec = MapperSpec::builder(order_schema())
            .rule(Rule::template("order_id", "{region}-{number}").trim())
            .rule(Rule::template("amount", "{whole}.{cents}"))
            .explicit_rules()
            .build()
            .expect("valid rules");
        let record = record(&[("region", "EU"), ("number", "7 "), ("whole", "12")]);

        let (mapped, explain) = spec.explain(&record);

        assert_eq!(mapped, spec.map(&record));
        let field = |name: &'static str| ExplainSource::Field(Cow::Borrowed(name));
        assert_eq!(
            explain.field("order_id"),
            Some(&explained_field(
                "order_id",
                [
                    explained(field("region"), Some("EU"), &[], None),
                    explained(field("number"), Some("7 "), &[], None),
                    explained(
                        ExplainSource::Template(Cow::Borrowed("{region}-{number}")),
                        Some("EU-7 "),
                        &[("trim", Some("EU-7"))],
                        Some(Value::Str(Cow::Borrowed("EU-7"))),
                    ),
                ],
            ))
        );
        assert_eq!(
            explain.field("amount"),
            Some(&explained_field(
                "amount",
                [
                    explained(field("whole"), Some("12"), &[], None),
                    explained(field("cents"), None, &[], None),
                ],
            ))
        );
    }

    #[test]
    fn explain_records_a_default_as_a_constant_read() {
        let spec = MapperSpec::builder(order_schema())
            .rule(Rule::new("quantity", "qty").trim().default("1"))
            .explicit_rules()
            .build()
            .expect("valid rule");
        let record = record(&[]);

        let (mapped, explain) = spec.explain(&record);

        assert_eq!(mapped, spec.map(&record));
        assert_eq!(
            explain.field("quantity"),
            Some(&explained_field(
                "quantity",
                [
                    explained(ExplainSource::Field(Cow::Borrowed("qty")), None, &[], None),
                    explained(ExplainSource::Constant, Some("1"), &[], Some(Value::Int(1))),
                ],
            ))
        );
    }

    #[test]
    fn explain_records_the_text_a_timestamp_op_writes() {
        let schema = OutputSchema::builder("order", 1)
            .field(Field::new("ordered_at", Type::Timestamp))
            .build()
            .expect("valid schema");
        let spec = MapperSpec::builder(schema)
            .rule(
                Rule::new("ordered_at", "at")
                    .trim()
                    .timestamp([LOCAL_TIME, UNIX_TIME])
                    .fallback("placed"),
            )
            .build()
            .expect("valid rule");
        let record = record(&[("at", " 253402300800"), ("placed", "2023-11-14 22:13:20")]);

        let (mapped, explain) = spec.explain(&record);

        assert_eq!(mapped, spec.map(&record));
        let field = |name| ExplainSource::Field(Cow::Borrowed(name));
        assert_eq!(
            explain.fields(),
            [explained_field(
                "ordered_at",
                [
                    explained(
                        field("at"),
                        Some(" 253402300800"),
                        &[("trim", Some("253402300800")), ("timestamp", None)],
                        None,
                    ),
                    explained(
                        field("placed"),
                        Some("2023-11-14 22:13:20"),
                        &[
                            ("trim", Some("2023-11-14 22:13:20")),
                            ("timestamp", Some("2023-11-14T22:13:20Z")),
                        ],
                        Timestamp::new(1_700_000_000, 0, 0).map(Value::Timestamp),
                    ),
                ],
            )]
        );
    }

    #[test]
    fn replace_substitutes_every_match_with_its_groups() {
        let cases = [
            (",", "", "1,234,567", "1234567"),
            (
                r"(\d+)-(\d+)",
                "${2}/${1}",
                "10-20 and 3-4",
                "20/10 and 4/3",
            ),
            (
                r"(?P<user>\w+)@(?P<host>\w+)",
                "${host}:${user}",
                "me@here",
                "here:me",
            ),
            ("(a)|(b)", "[${1}${2}]", "abc", "[a][b]c"),
            ("a", "${0}${0}", "banana", "baanaanaa"),
            ("x", "$$", "axb", "a$b"),
            ("é", "e", "café", "cafe"),
            ("zz", "y", "abc", "abc"),
        ];
        for (pattern, with, text, expected) in cases {
            assert_eq!(
                map_with(
                    Rule::new("order_id", "raw").replace(pattern, with),
                    &[("raw", text)]
                )
                .get("order_id"),
                Some(&Value::Str(Cow::Borrowed(expected))),
                "{pattern} {with} {text}"
            );
        }
    }

    #[test]
    fn map_with_scratch_gives_each_extract_its_own_buffer() {
        let spec = MapperSpec::builder(order_schema())
            .rule(Rule::new("order_id", "raw").extract(r"id=(?P<id>[\w-]+)"))
            .rule(Rule::new("quantity", "raw").extract(r"qty=(\d+)"))
            .rule(Rule::new("amount", "total").trim().extract(r"\$?([\d.]+)"))
            .build()
            .expect("valid rules");
        let mut scratch = spec.scratch();
        assert_eq!(scratch.locations.len(), 3);
        for fields in [
            &[("raw", "id=A-1 qty=3"), ("total", " $9.5 ")][..],
            &[("raw", "qty=7 id=B2")],
            &[("raw", "nothing"), ("total", "free")],
        ] {
            let record = record(fields);
            assert_eq!(
                spec.map_with_scratch(&record, &Context::default(), &mut scratch),
                spec.map(&record),
                "{fields:?}"
            );
        }
    }

    #[test]
    fn regex_size_limit_bounds_extract_and_classify_patterns() {
        const PATTERN: &str = r"(\w{500})";
        let build = |rule: Rule, limit: Option<usize>| {
            let builder = MapperSpec::builder(order_schema()).rule(rule);
            match limit {
                Some(bytes) => builder.regex_size_limit(bytes),
                None => builder,
            }
            .build()
        };
        let extract = || Rule::new("order_id", "message").extract(PATTERN);
        let classify = || Rule::new("order_id", "message").classify([(PATTERN, "word")]);
        for rule in [extract as fn() -> Rule, classify] {
            assert!(matches!(
                build(rule(), None),
                Err(SpecError::InvalidPattern {
                    kind: PatternErrorKind::Limit,
                    ..
                })
            ));
            assert!(build(rule(), Some(64 << 20)).is_ok());
        }
    }

    #[test]
    fn classify_names_the_rule_that_takes_its_patterns_over_the_limit() {
        const WIDE: &str = r"\w{10}";
        let build = |patterns: &[&'static str]| {
            MapperSpec::builder(order_schema())
                .rule(Rule::new("order_id", "message").classify(patterns.iter().map(|&p| (p, "v"))))
                .regex_size_limit(700_000)
                .build()
        };
        assert!(build(&[WIDE]).is_ok());
        for (patterns, rule) in [
            (&["a", WIDE, WIDE, "b"][..], 2),
            (&[WIDE, WIDE], 1),
            (&[WIDE, "a", "b", "c", WIDE], 4),
        ] {
            assert_eq!(
                build(patterns),
                Err(SpecError::InvalidPattern {
                    name: format!("classify.rules[{rule}].pattern"),
                    pattern: WIDE.into(),
                    kind: PatternErrorKind::Limit,
                }),
                "{patterns:?}"
            );
        }
    }

    #[test]
    fn specs_with_other_regex_limits_differ() {
        let build = |builder: MapperSpecBuilder| {
            builder
                .rule(Rule::new("order_id", "message").classify([("a", "b")]))
                .build()
                .expect("valid rules")
        };
        let default = build(MapperSpec::builder(order_schema()));
        assert_ne!(
            default,
            build(MapperSpec::builder(order_schema()).regex_cache_limit(4 << 20))
        );
        assert_ne!(
            default,
            build(MapperSpec::builder(order_schema()).classify_cache_limit(4 << 20))
        );
    }

    #[test]
    fn rejects_invalid_patterns_with_their_kind() {
        let cases = [
            (
                Rule::new("order_id", "raw").extract("(A-"),
                "extract.pattern",
                "(A-",
                PatternErrorKind::Syntax,
            ),
            (
                Rule::new("order_id", "raw").extract("(A++)"),
                "extract.pattern",
                "(A++)",
                PatternErrorKind::NestedRepetition,
            ),
            (
                Rule::new("order_id", "raw").extract("A-1"),
                "extract.pattern",
                "A-1",
                PatternErrorKind::CaptureGroups,
            ),
            (
                Rule::new("order_id", "raw").extract("(A|B)-(1)"),
                "extract.pattern",
                "(A|B)-(1)",
                PatternErrorKind::CaptureGroups,
            ),
            (
                Rule::new("order_id", "raw").classify([("timeout", "t"), ("(A-", "a")]),
                "classify.pattern",
                "(A-",
                PatternErrorKind::Syntax,
            ),
            (
                Rule::new("order_id", "raw").classify([("t(?=x)", "t")]),
                "classify.pattern",
                "t(?=x)",
                PatternErrorKind::LookAround,
            ),
            (
                Rule::new("order_id", "raw").replace("(A-", ""),
                "replace.pattern",
                "(A-",
                PatternErrorKind::Syntax,
            ),
        ];
        for (rule, name, pattern, kind) in cases {
            assert_eq!(
                MapperSpec::builder(order_schema()).rule(rule).build(),
                Err(SpecError::InvalidPattern {
                    name: name.into(),
                    pattern: pattern.into(),
                    kind,
                })
            );
        }
    }

    #[test]
    fn backtrack_steps_accept_and_bound_patterns_of_each_op() {
        let map = |rule: Rule, steps: u64, text: &str| {
            let spec = MapperSpec::builder(order_schema())
                .rule(rule)
                .backtrack_steps(steps)
                .build()?;
            let mut record = FieldRecord::new();
            record.insert("message", text.to_owned());
            let mapped = spec.map(&record);
            let emptied = mapped.emptied().any(|field| field.name() == "order_id");
            let value = match mapped.get("order_id") {
                Some(Value::Str(text)) => Some(text.to_string()),
                _ => None,
            };
            Ok::<_, SpecError>((value, emptied))
        };
        fn rule() -> Rule {
            Rule::new("order_id", "message")
        }
        let extract: fn() -> Rule = || rule().extract(r"(\w+)(?= HOST)");
        let replace: fn() -> Rule = || rule().replace(r"(?<=\d)(?<d>\d)(?!\d)", "<${d}>");
        let classify: fn() -> Rule = || {
            rule().classify([
                ("fatal", "a"),
                (r"login(?!.*success)", "b"),
                ("login", "c"),
                (r"(\w)\1", "d"),
            ])
        };
        for rule in [extract, replace, classify] {
            assert!(matches!(
                map(rule(), 0, ""),
                Err(SpecError::InvalidPattern { .. })
            ));
        }
        for (rule, text, expected) in [
            (extract, "a kim HOST", Some("kim")),
            (extract, "a kim", None),
            (replace, "12 3 456", Some("1<2> 3 45<6>")),
            (replace, "a", Some("a")),
            (classify, "login failed", Some("b")),
            (classify, "login success", Some("c")),
            (classify, "fatal login", Some("a")),
            (classify, "book", Some("d")),
            (classify, "ok", None),
        ] {
            let (value, _) = map(rule(), 10_000, text).expect("valid rule");
            assert_eq!(value.as_deref(), expected, "{text}");
        }
        for (rule, text) in [
            (extract, "word ".repeat(1000)),
            (replace, "12 ".repeat(1000)),
            (classify, "login success ".repeat(1000)),
        ] {
            assert_eq!(map(rule(), 1000, &text), Ok((None, true)), "{text}");
        }
        assert_eq!(
            map(rule().replace("(?=a)b*", "c"), 1000, ""),
            Err(SpecError::InvalidArgument {
                name: "replace.pattern".into(),
                value: "(?=a)b*".into(),
            })
        );
    }

    fn kept_texts(
        classifiers: impl IntoIterator<Item = Classifier>,
        rules: impl IntoIterator<Item = Rule>,
    ) -> (usize, usize) {
        let schema = OutputSchema::builder("order", 1)
            .field(Field::new("sku", Type::String))
            .field(Field::new("family", Type::String))
            .field(Field::new("number", Type::Int))
            .field(Field::new("shipped_at", Type::Timestamp))
            .field(Field::new("packed_at", Type::Timestamp))
            .field(Field::new("parts", Type::String).list())
            .build()
            .expect("valid schema");
        let builder = MapperSpec::builder(schema).explicit_rules();
        let builder = (classifiers.into_iter()).fold(builder, MapperSpecBuilder::classifier);
        let builder = rules.into_iter().fold(builder, MapperSpecBuilder::rule);
        let spec = builder.build().expect("valid rules");
        (spec.classifier_texts, spec.rule_texts)
    }

    #[test]
    fn keeps_a_text_where_sources_with_the_same_leading_ops_part_or_end() {
        let sku = || Ops::new().extract(r"sku (B-\d+)");
        let from = |target: &str, ops: Ops| Rule::new(target, "note").with_ops(ops);
        let texts = |rules: Vec<Rule>| kept_texts([], rules).1;
        assert_eq!(
            texts(vec![
                from("sku", sku()),
                from("family", sku().split('-', 0)),
                from("number", sku().split('-', 1)),
            ]),
            1
        );
        assert_eq!(
            texts(vec![
                from("sku", sku()),
                from("family", sku().lowercase()),
                from("number", sku().lowercase().split('-', 1)),
            ]),
            2
        );
        assert_eq!(
            texts(vec![
                from("sku", Ops::new().trim().extract(r"(\d+)")),
                from("family", Ops::new().trim().extract(r"(\d+)").lowercase()),
            ]),
            1
        );
        assert_eq!(
            texts(vec![from("sku", sku()), from("family", sku())]),
            1,
            "all the ops of two sources"
        );
        for (rules, why) in [
            (vec![from("sku", sku())], "one source"),
            (
                vec![
                    from("sku", sku()),
                    Rule::new("family", "memo").with_ops(sku()),
                ],
                "two source fields",
            ),
            (
                vec![
                    from("sku", Ops::new().trim().split(' ', 0)),
                    from("family", Ops::new().trim().split(' ', 1)),
                    from("number", Ops::new().empty_as_none()),
                    Rule::new("parts", "note").with_ops(Ops::new().empty_as_none()),
                ],
                "ops that take a part of the text",
            ),
            (
                vec![
                    from("sku", sku().split('-', 0)),
                    from("family", Ops::new().extract(r"sku (C-\d+)").split('-', 0)),
                ],
                "two patterns",
            ),
        ] {
            assert_eq!(texts(rules), 0, "{why}");
        }
    }

    #[test]
    fn keeps_no_text_that_a_source_reads_in_another_way() {
        let sku = || Ops::new().extract(r"sku (B-\d+)");
        let time = || Ops::new().extract(r"at (\S+ \S+)").timestamp([LOCAL_TIME]);
        let from = |target: &str, ops: Ops| Rule::new(target, "note").with_ops(ops);
        let texts = |rules: Vec<Rule>| kept_texts([], rules).1;
        assert_eq!(
            texts(vec![from("shipped_at", time()), from("packed_at", time())]),
            1,
            "the text before the `timestamp` op that reads the value"
        );
        assert_eq!(
            texts(vec![
                from("shipped_at", time()),
                from("sku", time()),
                from("family", time()),
            ]),
            2,
            "and the text of the `timestamp` op for the fields that take it"
        );
        assert_eq!(
            texts(vec![from("parts", sku()), from("sku", sku())]),
            0,
            "a list that no op splits"
        );
        assert_eq!(
            texts(vec![
                from("parts", sku().split_all('-').lowercase()),
                from("sku", sku()),
            ]),
            1,
            "the text before the op that splits a list"
        );
        let custom = Ops::new().via(StripPrefix('#'));
        let after_custom = |target: &str| from(target, custom.clone().extract(r"(\d+)"));
        assert_eq!(texts(vec![after_custom("sku"), after_custom("family")]), 0);
        let before_custom = |target: &str| from(target, sku()).with_ops(custom.clone());
        assert_eq!(
            texts(vec![before_custom("sku"), before_custom("family")]),
            1
        );
    }

    #[test]
    fn keeps_texts_for_candidates_conditions_and_classifiers() {
        let sku = || Ops::new().extract(r"sku (B-\d+)");
        let candidate = |from: &str| Candidate::new(from).with_ops(sku());
        assert_eq!(
            kept_texts(
                [],
                [
                    Rule::candidates("sku", [candidate("note"), candidate("memo")]).lowercase(),
                    Rule::new("family", "memo").with_ops(sku()).fallback("note"),
                    Rule::new("number", "note").with_ops(sku().split('-', 1)),
                ]
            ),
            (0, 2)
        );
        let when = |text: &str| Condition::equals("note", text).with_ops(sku());
        assert_eq!(
            kept_texts(
                [],
                [
                    Rule::constant("family", "b").when(when("B-1")),
                    Rule::constant("family", "c").when(Condition::any([
                        when("B-2"),
                        Condition::all([when("B-3"), Condition::exists("memo")]),
                    ])),
                    Rule::new("sku", "note").with_ops(sku()),
                ]
            ),
            (0, 1)
        );
        let classifier = |fields: [&str; 1]| {
            Classifier::new("note", fields)
                .with_ops(sku())
                .rule(ClassifierRule::new("B-1").when(when("B-1")))
        };
        assert_eq!(
            kept_texts(
                [classifier(["kind"]), classifier(["tier"])],
                [Rule::new("sku", "note").with_ops(sku())]
            ),
            (1, 0),
            "a rule reads the fields that the classifiers give"
        );
    }
}
