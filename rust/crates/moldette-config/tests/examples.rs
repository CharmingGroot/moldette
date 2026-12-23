use moldette_config::{Examples, ExpectedStatus, ExpectedValue, LoadErrorKind, ValueKind};

fn text(text: &str) -> ExpectedValue {
    ExpectedValue::Text(text.to_owned())
}

#[test]
fn keeps_scalars_as_written_and_drops_the_last_line_break() {
    let yaml = "\u{feff}- name: a\n  record: |\n    x\n    y\n  fields: {code: 0300, level: 1.50, done: true, note: null, tags: [a, 1], quoted: \"null\"}\n- record: \"\"\n  status: emptied\n";
    let examples = Examples::from_yaml(yaml).expect("examples").examples;
    assert_eq!(examples.len(), 2);
    assert_eq!(examples[0].name.as_deref(), Some("a"));
    assert_eq!(examples[0].record, "x\ny");
    assert_eq!(examples[0].status, ExpectedStatus::Ok);
    let expected = [
        ("code", text("0300")),
        ("level", text("1.50")),
        ("done", text("true")),
        ("note", ExpectedValue::Absent),
        (
            "tags",
            ExpectedValue::List(vec!["a".to_owned(), "1".to_owned()]),
        ),
        ("quoted", text("null")),
    ];
    assert_eq!(
        examples[0].fields,
        expected.map(|(name, value)| (name.to_owned(), value))
    );
    assert_eq!(examples[1].status, ExpectedStatus::Emptied);
    let position = examples[1].position.expect("position in YAML");
    assert_eq!(position.line(), 6);
}

#[test]
fn reads_the_same_examples_from_json() {
    let json = r#"[{"record":"x","fields":{"level":1.5,"done":true,"note":null}}]"#;
    let yaml = "- {record: x, fields: {level: 1.5, done: true, note: null}}";
    let from_json = Examples::from_json(json).expect("JSON").examples;
    let from_yaml = Examples::from_yaml(yaml).expect("YAML").examples;
    assert_eq!(from_json[0].fields, from_yaml[0].fields);
    assert_eq!(from_json[0].position, None);
}

#[test]
fn rejects_what_an_example_cannot_hold() {
    let mismatch = LoadErrorKind::TypeMismatch;
    let key = |key: &str| key.to_owned();
    for (yaml, path, kind) in [
        ("", "", mismatch(ValueKind::Sequence)),
        ("record: x", "", mismatch(ValueKind::Sequence)),
        ("- {}", "[0]", LoadErrorKind::MissingKey(key("record"))),
        (
            "- {record: x, field: {}}",
            "[0]",
            LoadErrorKind::UnknownKey(key("field")),
        ),
        (
            "- {record: x, fields: {a: 1, a: 2}}",
            "[0].fields",
            LoadErrorKind::DuplicateKey(key("a")),
        ),
        (
            "- {record: x, fields: {a: {b: 1}}}",
            "[0].fields.a",
            mismatch(ValueKind::String),
        ),
        (
            "- {record: x, status: okay}",
            "[0].status",
            LoadErrorKind::UnknownStatus(key("okay")),
        ),
        (
            "- {record: x, status: malformed, fields: {a: 1}}",
            "[0].status",
            LoadErrorKind::ConflictingKeys(key("status"), key("fields")),
        ),
    ] {
        let err = Examples::from_yaml(yaml).expect_err(yaml);
        assert_eq!((err.path(), err.kind()), (path, &kind), "{yaml}");
    }
}
