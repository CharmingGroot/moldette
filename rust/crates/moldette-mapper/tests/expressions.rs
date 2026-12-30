use std::thread;

use moldette_core::{
    Context, ExplainSource, ExpressionErrorKind, Field, FieldRecord, Mapped, OutputSchema,
    PatternErrorKind, SpecError, Type, Value,
};
use moldette_mapper::{
    Classifier, ClassifierRule, Condition, MapperSpec, MapperSpecBuilder, Ops, Rule,
};

fn builder() -> MapperSpecBuilder {
    let schema = OutputSchema::builder("order", 1)
        .field(Field::new("total", Type::Float))
        .field(Field::new("code", Type::String))
        .field(Field::new("tier", Type::String))
        .field(Field::new("skus", Type::String).list())
        .build()
        .expect("valid schema");
    MapperSpec::builder(schema)
}

fn record<'a>(fields: &[(&'a str, &'a str)]) -> FieldRecord<'a> {
    let mut record = FieldRecord::new();
    for &(name, text) in fields {
        record.insert(name, text);
    }
    record
}

fn rejected(rule: Rule) -> SpecError {
    builder().rule(rule).build().expect_err("rule is rejected")
}

#[test]
fn rejects_an_expression_with_ops_or_a_fallback_and_for_a_list_field() {
    let argument = |name: &str, value: &str| SpecError::InvalidArgument {
        name: name.into(),
        value: value.into(),
    };
    assert_eq!(
        rejected(Rule::expression("code", "id").fallback("sku")),
        argument("expr.fallback", "sku")
    );
    assert_eq!(
        rejected(Rule::expression("code", "id").trim()),
        argument("expr.via", "")
    );
    let SpecError::InvalidExpression { field, error, .. } =
        rejected(Rule::expression("skus", "id"))
    else {
        panic!("an expression for a list field");
    };
    assert_eq!(field.as_deref(), Some("skus"));
    assert_eq!(error.kind(), ExpressionErrorKind::Type);
    rejected(Rule::new("code", "id").when(Condition::expression("true").with_ops(Ops::new())));
}

#[test]
fn reports_the_kind_of_a_rejected_pattern() {
    let rule = Rule::new("code", "id").when(Condition::expression("matches(id, 'a++')"));
    let SpecError::InvalidExpression { field, error, .. } = rejected(rule) else {
        panic!("a rejected pattern");
    };
    assert_eq!(field, None);
    assert_eq!(
        error.kind(),
        ExpressionErrorKind::Pattern(PatternErrorKind::NestedRepetition)
    );
}

#[test]
fn each_extract_of_expressions_keeps_its_own_captures() {
    let spec = builder()
        .rule(
            Rule::expression(
                "code",
                r##"concat(extract(id, "(\\d+)"), extract(note, "#(\\w)"))"##,
            )
            .when(Condition::expression(
                r#"extract(note, "(\\w+)$") == "b" && extract(id, "^(\\w)") == "o""#,
            )),
        )
        .rule(Rule::new("tier", "id").extract("([a-z]+)"))
        .build()
        .expect("valid rules");
    let records = [
        record(&[("id", "o-17"), ("note", "#x b")]),
        record(&[("id", "o-9"), ("note", "#y c")]),
        record(&[("id", "o-1"), ("note", "#z b")]),
    ];
    let codes: Vec<_> = records.iter().map(|record| spec.map(record)).collect();
    let code = |i: usize| codes[i].get("code");
    assert_eq!(code(0), Some(&Value::Str("17x".into())));
    assert_eq!(code(1), None);
    assert_eq!(code(2), Some(&Value::Str("1z".into())));
    assert!(codes.iter().all(|mapped| mapped.get("tier").is_some()));

    let mut scratch = spec.scratch();
    for (record, expected) in records.iter().zip(&codes) {
        let mapped = spec.map_with_scratch(record, &Context::default(), &mut scratch);
        assert_eq!(&mapped, expected);
    }
}

#[test]
fn explains_the_reads_and_functions_of_an_expression() {
    let text = "round(float(price) * int(quantity), 1)";
    let spec = builder()
        .rule(Rule::expression("total", text).when(Condition::expression(
            r#"trim(status) == "paid" && exists(price)"#,
        )))
        .rule(Rule::expression("code", "trim(id) ?? sku"))
        .rule(Rule::expression("tier", "extract(sku, '(z)')"))
        .build()
        .expect("valid rules");
    let record = record(&[
        ("price", "2.55"),
        ("quantity", "3"),
        ("status", " paid"),
        ("sku", "A-1"),
    ]);
    let (mapped, explain) = spec.explain(&record);
    assert_eq!(mapped, spec.map(&record));

    let total = explain.field("total").expect("explained field");
    let condition = &total.conditions()[0];
    assert_eq!(condition.field(), None);
    assert_eq!(
        condition.expression(),
        Some(r#"trim(status) == "paid" && exists(price)"#)
    );
    let reads: Vec<_> = (condition.reads().iter())
        .map(|read| (read.source().clone(), read.text()))
        .collect();
    assert_eq!(
        reads,
        [
            (ExplainSource::Field("status".into()), Some(" paid")),
            (ExplainSource::Field("price".into()), Some("2.55")),
        ]
    );
    let steps: Vec<_> = (condition.steps().iter())
        .map(|step| (step.op(), step.output()))
        .collect();
    assert_eq!(steps, [("trim", Some("paid")), ("exists", Some("true"))]);
    assert!(condition.holds());

    let value = total.reads().last().expect("the expression");
    assert_eq!(value.source(), &ExplainSource::Expression(text.into()));
    assert_eq!(value.text(), Some("7.6"));
    assert_eq!(value.value(), Some(&Value::Float(7.6)));
    let steps: Vec<_> = (value.steps().iter())
        .map(|step| (step.op(), step.output()))
        .collect();
    assert_eq!(
        steps,
        [
            ("float", Some("2.55")),
            ("int", Some("3")),
            ("round", Some("7.6")),
        ]
    );

    let code = explain.field("code").expect("explained field");
    let texts: Vec<_> = code.reads().iter().map(|read| read.text()).collect();
    assert_eq!(texts, [None, Some("A-1"), Some("A-1")]);

    let tier = explain.field("tier").expect("explained field");
    let failed = tier.reads().last().expect("the expression");
    assert_eq!((failed.text(), failed.value()), (None, None));
    assert_eq!(failed.steps()[0].output(), None);
    assert_eq!(explain.clone().into_owned(), explain);
}

#[test]
fn a_backtracking_match_gives_no_value_when_its_steps_run_out() {
    let holds = |steps: u64| {
        let spec = builder()
            .backtrack_steps(steps)
            .rule(Rule::expression(
                "code",
                r"string(matches(id, '^(?=.*x)a+$'))",
            ))
            .build()
            .expect("valid rules");
        let text = "a".repeat(1_000);
        let mapped = spec.map(&record(&[("id", &text)])).into_owned();
        (
            mapped.get("code").cloned(),
            mapped.emptied().next().map(|field| field.by().to_owned()),
        )
    };
    assert_eq!(holds(1_000_000), (Some(Value::Str("false".into())), None));
    assert_eq!(holds(10), (None, Some("matches".into())));
}

#[test]
fn expressions_at_the_depth_limit_fit_the_stack_of_a_thread() {
    let nested = |open: &str, inner: &str, close: &str| open.repeat(63) + inner + &close.repeat(63);
    let texts = [
        nested("(", "id", ")"),
        nested("trim(", "id", ")"),
        nested("concat(id, ", "id", ")"),
        nested("if(true, ", "id", ", id)"),
        nested("id ?? ", "id", ""),
    ];
    let map = move || {
        for text in texts {
            let spec = builder()
                .rule(Rule::expression("code", text.as_str()))
                .rule(Rule::expression("tier", text.as_str()))
                .build()
                .expect("valid rules");
            let mapped = spec.map(&record(&[("id", "x")])).into_owned();
            assert!(mapped.get("code").is_some(), "{text}");
        }
    };
    let thread = thread::Builder::new().stack_size(2 * 1024 * 1024);
    let mapped = thread.spawn(map).expect("a thread").join();
    mapped.expect("the stack is large enough");
}

#[test]
fn rules_that_share_parts_give_the_results_of_each_rule_alone() {
    let texts = [
        "float(total) * 2.0 > 10.0",
        "float(total) * 2.0 > 10.0 || code == \"A\"",
        "if(float(total) * 2.0 > 10.0, 1, 0) + if(code == \"A\", 1, 0) >= 1",
        "((float(total) > 5.0) ?? false) && matches(code, \"^[A-C]\")",
        "!(matches(code, \"^[A-C]\") ?? true)",
        "matches(code, \"^[A-C]\") && matches(code, \"[0-9]$\") && float(total) > 5.0",
        "(int(total) > 5) ?? exists(code)",
        "int(total) / int(code) > 1.0",
        "uppercase(trim(code)) in [\"A\", \"B7\"]",
        "uppercase(trim(code)) != \"A\"",
    ];
    let spec = |texts: &[&str]| {
        let mut schema = OutputSchema::builder("order", 1);
        for index in 0..texts.len() {
            schema = schema.field(Field::new(format!("t{index}"), Type::Bool));
        }
        let mut builder = MapperSpec::builder(schema.build().expect("valid schema"));
        for (index, text) in texts.iter().enumerate() {
            builder = builder.rule(Rule::expression(format!("t{index}"), *text));
        }
        builder.build().expect("valid rules")
    };
    let together = spec(&texts);
    let alone = texts.map(|text| spec(&[text]));
    for total in [None, Some("4"), Some("5.5"), Some("12"), Some("none")] {
        for code in [None, Some("A"), Some(" b7"), Some("0"), Some("3"), Some("")] {
            let mut order = FieldRecord::new();
            for (name, text) in [("total", total), ("code", code)] {
                if let Some(text) = text {
                    order.insert(name, text);
                }
            }
            let mapped = together.map(&order);
            assert_eq!(mapped, together.explain(&order).0);
            for (index, alone) in alone.iter().enumerate() {
                let (name, own) = (format!("t{index}"), alone.map(&order));
                let reason = |mapped: &Mapped<'_>, name: &str| {
                    let mut emptied = mapped.emptied();
                    let field = emptied.find(|field| field.name() == name);
                    field.map(|field| field.by().to_owned())
                };
                assert_eq!(mapped.get(&name), own.get("t0"), "{name} {order:?}");
                assert_eq!(
                    reason(&mapped, &name),
                    reason(&own, "t0"),
                    "{name} {order:?}"
                );
            }
        }
    }
}

#[test]
fn a_rule_shares_nothing_with_a_classifier_that_gives_the_field_it_reads() {
    let condition = || Condition::expression("code == \"A\"");
    let classifier = Classifier::new("code", ["code"])
        .rule(ClassifierRule::without_pattern(condition()).value("code", "B"))
        .rule(ClassifierRule::without_pattern(condition()).value("code", "C"));
    let spec = builder()
        .classifier(classifier)
        .rule(Rule::expression("tier", "string(code == \"A\")"))
        .rule(Rule::expression("code", "if(code == \"A\", \"x\", code)"))
        .build()
        .expect("valid rules");
    let order = record(&[("code", "A")]);
    let mapped = spec.map(&order);
    assert_eq!(mapped.get("tier"), Some(&Value::Str("false".into())));
    assert_eq!(mapped.get("code"), Some(&Value::Str("B".into())));
}

#[test]
fn gives_the_least_the_greatest_the_absolute_value_and_a_power() {
    let spec = |text: &str| {
        let schema = OutputSchema::builder("order", 1)
            .field(Field::new("total", Type::Float))
            .build()
            .expect("valid schema");
        MapperSpec::builder(schema)
            .rule(Rule::expression("total", text))
            .build()
    };
    let record = record(&[
        ("total", "820"),
        ("counted", "7"),
        ("expected", "12"),
        ("weeks", "2"),
        ("least", "-9223372036854775808"),
        ("status", "paid"),
    ]);
    for (text, expected) in [
        ("min(float(total) * 0.1, 50)", Some(50.0)),
        ("min(float(total) * 0.01, 50)", Some(8.2)),
        ("max(int(counted), int(expected), 9)", Some(12.0)),
        ("min(int(counted), int(expected), 9)", Some(7.0)),
        ("min(0.0, -0.0)", Some(0.0)),
        ("max(-0.0, 0.0)", Some(-0.0)),
        ("min(int(counted), int(absent))", None),
        ("abs(int(counted) - int(expected))", Some(5.0)),
        ("abs(-1.5)", Some(1.5)),
        ("abs(int(least))", None),
        ("abs(int(least)) ?? 0", Some(0.0)),
        ("pow(0.5, int(weeks))", Some(0.25)),
        ("pow(1.1, 10)", Some(2.593_742_460_100_002_3)),
        ("pow(int(weeks), 0.5)", Some(std::f64::consts::SQRT_2)),
        ("pow(-8, 0.5)", None),
        ("pow(10, 400) ?? 1", Some(1.0)),
    ] {
        let spec = spec(text).expect("valid rule");
        let mapped = spec.map(&record);
        let bits = mapped.get("total").map(|value| match value {
            Value::Float(value) => value.to_bits(),
            other => panic!("{text} gives {other:?}"),
        });
        assert_eq!(bits, expected.map(f64::to_bits), "{text}");
    }
    for (text, kind) in [
        ("min(1)", ExpressionErrorKind::Argument),
        ("max(1, status)", ExpressionErrorKind::Type),
        ("abs(status)", ExpressionErrorKind::Type),
        ("abs(1, 2)", ExpressionErrorKind::Argument),
        ("pow(2)", ExpressionErrorKind::Argument),
        ("pow(2, status)", ExpressionErrorKind::Type),
    ] {
        let Err(SpecError::InvalidExpression { error, .. }) = spec(text) else {
            panic!("{text} is rejected");
        };
        assert_eq!(error.kind(), kind, "{text}");
    }
}
