use std::borrow::Cow;

use moldette_core::{Context, Field, FieldRecord, Mapped, OutputSchema, SpecError, Type, Value};
use moldette_mapper::{
    Classifier, ClassifierRule, Comparison, Condition, MapperSpec, MapperSpecBuilder, Ops, Rule,
};
use regex::Regex;

fn builder() -> MapperSpecBuilder {
    let schema = OutputSchema::builder("event", 1)
        .field(Field::new("code", Type::String))
        .field(Field::new("level", Type::Int))
        .field(Field::new("title", Type::String))
        .build()
        .expect("valid schema");
    MapperSpec::builder(schema)
}

fn message_classifier() -> Classifier {
    Classifier::new("message", ["code", "level"])
        .rule(
            ClassifierRule::new("disk.*full")
                .value("code", "E-101")
                .value("level", "3"),
        )
        .rule(
            ClassifierRule::new("timed? ?out")
                .when(Condition::equals("service", "payment"))
                .value("code", "E-201")
                .value("level", "4"),
        )
        .rule(
            ClassifierRule::without_pattern(Condition::compare(
                "status",
                Comparison::GreaterOrEqual,
                "500",
            ))
            .value("code", "E-900"),
        )
        .default("code", "NONE")
}

fn record<'a>(fields: &[(&'a str, &'a str)]) -> FieldRecord<'a> {
    let mut record = FieldRecord::new();
    for &(name, text) in fields {
        record.insert(name, text);
    }
    record
}

fn code_and_level(mapped: &Mapped<'_>) -> (Option<String>, Option<i64>) {
    let code = match mapped.get("code") {
        Some(Value::Str(code)) => Some(code.to_string()),
        _ => None,
    };
    let level = match mapped.get("level") {
        Some(Value::Int(level)) => Some(*level),
        _ => None,
    };
    (code, level)
}

#[test]
fn gives_the_values_of_the_first_rule_that_applies() {
    let spec = builder().classifier(message_classifier()).build();
    let spec = spec.expect("valid spec");
    for (fields, code, level) in [
        (&[("message", "disk 1 full")][..], "E-101", Some(3)),
        (
            &[("message", "time out"), ("service", "payment")],
            "E-201",
            Some(4),
        ),
        (
            &[("message", "time out"), ("service", "mail")],
            "NONE",
            None,
        ),
        (&[("message", "time out"), ("status", "503")], "E-900", None),
        (&[("status", "503")], "E-900", None),
        (&[("status", "200")], "NONE", None),
    ] {
        let mapped = spec.map(&record(fields));
        let expected = (Some(code.to_owned()), level);
        assert_eq!(code_and_level(&mapped), expected, "{fields:?}");
        assert_eq!(mapped.emptied().count(), 0, "{fields:?}");
    }
}

#[test]
fn rules_read_the_values_as_fields() {
    let spec = builder()
        .classifier(message_classifier())
        .rule(
            Rule::template("title", "{code}: {message}").when(Condition::one_of("code", ["E-101"])),
        )
        .rule(Rule::new("level", "level").default("0"))
        .build()
        .expect("valid spec");
    let full = [("message", "disk full")];
    let full = record(&full);
    let mapped = spec.map(&full);
    assert_eq!(
        mapped.get("title"),
        Some(&Value::Str("E-101: disk full".into()))
    );
    let other = record(&[("message", "ready")]);
    let mapped = spec.map(&other);
    assert_eq!(mapped.get("title"), None);
    assert_eq!(code_and_level(&mapped), (Some("NONE".into()), Some(0)));
}

#[test]
fn values_borrow_from_the_spec() {
    let spec = builder().classifier(message_classifier()).build();
    let spec = spec.expect("valid spec");
    let mut owned = FieldRecord::new();
    owned.insert("message", String::from("disk full"));
    assert!(matches!(
        spec.map(&owned).get("code"),
        Some(Value::Str(Cow::Borrowed("E-101")))
    ));
}

#[test]
fn reads_the_text_from_a_template_and_through_ops() {
    let by_template = Classifier::template("{service}/{message}", ["code"])
        .rule(ClassifierRule::new("^mail/").value("code", "M"));
    let by_ops = Classifier::coalesce(["message", "text"], ["level"])
        .with_ops(Ops::new().extract(r"\[(\w+)\]").lowercase())
        .rule(ClassifierRule::new("^warn$").value("level", "2"));
    let spec = builder().classifier(by_template).classifier(by_ops);
    let spec = spec.build().expect("valid spec");
    for (fields, expected) in [
        (
            &[("service", "mail"), ("message", "[WARN] full")][..],
            (Some("M".to_owned()), Some(2)),
        ),
        (&[("text", "[WARN] full")], (None, Some(2))),
        (&[("message", "WARN")], (None, None)),
    ] {
        let record = record(fields);
        let mut scratch = spec.scratch();
        let context = Context::default();
        let mapped = spec.map_with_scratch(&record, &context, &mut scratch);
        assert_eq!(code_and_level(&mapped), expected, "{fields:?}");
        assert_eq!(mapped, spec.map(&record));
        assert_eq!(mapped, spec.explain(&record).0);
    }
}

#[test]
fn explain_names_the_rule_the_tests_and_the_values() {
    let classifier = message_classifier().with_ops(Ops::new().trim());
    let spec = builder().classifier(classifier).build();
    let spec = spec.expect("valid spec");
    let raw = [("message", " time out "), ("service", "payment")];
    let record = record(&raw);
    let (_, explain) = spec.explain(&record);
    let [classifier] = explain.classifiers() else {
        panic!("{explain:?}");
    };
    assert_eq!(classifier.rule(), Some(1));
    let values: Vec<_> = classifier.values().collect();
    assert_eq!(values, [("code", "E-201"), ("level", "4")]);
    let tests: Vec<_> = (classifier.conditions().iter())
        .map(|test| (test.rule(), test.field(), test.holds()))
        .collect();
    assert_eq!(tests, [(1, Some("service"), true)]);
    let [read] = classifier.reads() else {
        panic!("{classifier:?}");
    };
    assert_eq!(read.text(), Some(" time out "));
    assert_eq!(read.steps()[0].output(), Some("time out"));
    let code = explain.field("code").expect("field");
    assert_eq!(code.reads()[0].text(), Some("E-201"));
    assert_eq!(explain.clone().into_owned(), explain);
}

#[test]
fn gives_no_value_when_the_patterns_need_more_steps() {
    let classifier = Classifier::new("message", ["code"])
        .rule(ClassifierRule::new(r"(?=(a+))\1b").value("code", "1"))
        .rule(ClassifierRule::new("^a").value("code", "2"))
        .default("code", "NONE");
    let spec = builder().classifier(classifier).backtrack_steps(200);
    let spec = spec.build().expect("valid spec");
    let long = "a".repeat(500);
    for (text, code) in [("aab", Some("1")), ("ac", Some("2")), (&long, None)] {
        let mapped = spec.map(&record(&[("message", text)]));
        assert_eq!(code_and_level(&mapped).0.as_deref(), code, "{text}");
    }
}

#[test]
fn rejects_a_classifier_that_is_not_valid() {
    let rule = || ClassifierRule::new("a").value("code", "1");
    let valid = || Classifier::new("message", ["code"]).rule(rule());
    let argument = |name: &str, value: &str| {
        Err(SpecError::InvalidArgument {
            name: name.into(),
            value: value.into(),
        })
    };
    let split = Ops::new().split_all(',');
    for (classifiers, expected) in [
        (
            vec![Classifier::new("message", ["code"])],
            argument("classifier.rules", ""),
        ),
        (
            vec![Classifier::new("message", [""; 0]).rule(ClassifierRule::new("a"))],
            argument("classifier.fields", ""),
        ),
        (
            vec![valid().rule(rule().value("kind", "1"))],
            argument("classifier.values", "kind"),
        ),
        (
            vec![valid().rule(rule().value("code", "2"))],
            argument("classifier.values", "code"),
        ),
        (
            vec![valid().default("kind", "1")],
            argument("classifier.default", "kind"),
        ),
        (vec![valid().with_ops(split)], argument("split.index", "")),
        (
            vec![Classifier::coalesce([""; 0], ["code"]).rule(rule())],
            argument("coalesce.from", ""),
        ),
        (
            vec![Classifier::template("{", ["code"]).rule(rule())],
            argument("template", "{"),
        ),
        (
            vec![valid(), valid()],
            Err(SpecError::DuplicateField("code".into())),
        ),
        (
            vec![Classifier::new("message", ["code", ""]).rule(rule())],
            Err(SpecError::EmptyFieldName),
        ),
        (vec![valid()], Ok(())),
    ] {
        let spec = classifiers
            .into_iter()
            .fold(builder(), MapperSpecBuilder::classifier);
        assert_eq!(spec.build().map(drop), expected);
    }
    let invalid = valid().rule(ClassifierRule::new("(").value("code", "1"));
    let error = builder().classifier(invalid).build().map(drop);
    assert!(
        matches!(&error, Err(SpecError::InvalidPattern { name, .. }) if name == "classifier.pattern"),
        "{error:?}"
    );
}

/// Compares each engine with a loop over the rules.
#[test]
fn finds_the_rule_a_loop_finds() {
    const PATTERNS: [&str; 10] = [
        "disk",
        "(?i)DISK",
        "full",
        r"\d+",
        "disk.*full",
        "",
        "[a-f]",
        "(paid|late)",
        "x",
        "paid",
    ];
    const LOOKAHEADS: [(&str, &str); 2] = [("(?=disk)d", "disk"), ("paid(?=late)", "paidlate")];
    const WORDS: [&str; 8] = ["disk", "DISK", "full", "7", "paid", "late", " ", "z"];
    let mut state = 320_u64;
    let mut next = |limit: usize| {
        state = state
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1);
        (state >> 33) as usize % limit
    };
    let (mut found, mut none) = (0, 0);
    for round in 0..400 {
        let mut classifier = Classifier::new("text", ["code"]);
        let mut loop_rules: Vec<(Option<Regex>, Option<String>)> = Vec::new();
        for i in 0..1 + next(12) {
            let when = (next(3) > 0).then(|| next(4).to_string());
            let condition = when.as_ref().map(|when| Condition::equals("kind", when));
            let (rule, linear) = match (next(5), condition) {
                (0, Some(condition)) => (ClassifierRule::without_pattern(condition), None),
                (kind, condition) => {
                    let (pattern, linear) = match kind {
                        1 => LOOKAHEADS[next(2)],
                        _ => [(PATTERNS[next(10)]); 2].into(),
                    };
                    let rule = ClassifierRule::new(pattern);
                    let rule = match condition {
                        Some(condition) => rule.when(condition),
                        None => rule,
                    };
                    (rule, Some(Regex::new(linear).expect("valid pattern")))
                }
            };
            classifier = classifier.rule(rule.value("code", i.to_string()));
            loop_rules.push((linear, when));
        }
        // Without a cache there is no DFA, so the texts are searched.
        let spec = builder()
            .classifier(classifier)
            .backtrack_steps(100_000)
            .classify_cache_limit(if round % 2 == 0 { 1 << 20 } else { 0 })
            .build()
            .expect("valid spec");
        for _ in 0..40 {
            let text: String = (0..next(6)).map(|_| WORDS[next(8)]).collect();
            let kind = next(4).to_string();
            let has_text = next(8) > 0;
            let mut record = record(&[("kind", &kind)]);
            if has_text {
                record.insert("text", text.as_str());
            }
            let expected = loop_rules.iter().position(|(pattern, when)| {
                pattern
                    .as_ref()
                    .is_none_or(|p| has_text && p.is_match(&text))
                    && when.as_ref().is_none_or(|when| *when == kind)
            });
            *(if expected.is_some() {
                &mut found
            } else {
                &mut none
            }) += 1;
            let expected = expected.map(|rule| rule.to_string());
            let mapped = spec.map(&record);
            assert_eq!(code_and_level(&mapped).0, expected, "{text:?} {kind}");
            assert_eq!(spec.explain(&record).0, mapped);
        }
    }
    assert!(found > 1_000 && none > 1_000, "{found} {none}");
}
