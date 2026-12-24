use std::thread;

use moldette_core::{
    Context, ExplainSource, ExpressionErrorKind, Field, FieldRecord, OutputSchema,
    PatternErrorKind, SpecError, Type, Value,
};
use moldette_mapper::{Condition, MapperSpec, MapperSpecBuilder, Ops, Rule};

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
