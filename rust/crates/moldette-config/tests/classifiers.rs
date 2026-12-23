mod common;

use common::{build_error, build_yaml, invalid_argument, invalid_pattern, placed, spec};
use moldette_config::{Config, DiagnosticKind, LoadErrorKind, Registry, Severity, SourceEntry};
use moldette_core::{FieldRecord, SpecError, Value};

const EVENTS: &str = r#"schemas:
  - name: event
    version: 1
    fields:
      - {name: id, type: string}
      - {name: code, type: string}
      - {name: severity, type: int}
parser:
  format: json
  fields: {id: /id, message: /message, service: /service, tags: /tags/-}
mapper:
  schema: {name: event, version: 1}
  classifiers:
    - from: message
      via: [trim]
      fields: [code, level]
      rules:
        - pattern: "disk full"
          values: {code: E-101, level: high}
        - pattern: "timeout"
          when: {field: service, equals: payment}
          values: {code: E-201}
        - when: {field: tags, exists: true}
          values: {code: E-900}
      default: {code: NONE}
  rules:
    - target: severity
      from: level
      via:
        - lookup: {table: {high: "3"}}
resp:
  schema: {name: event, version: 1}
"#;

fn events(from: &str, to: &str) -> String {
    assert!(EVENTS.contains(from), "{from}");
    EVENTS.replacen(from, to, 1)
}

fn load_error(text: &str) -> moldette_config::LoadError {
    Config::from_yaml(text).expect_err("configuration is rejected")
}

fn diagnostics(text: &str) -> Vec<(DiagnosticKind, String, Severity)> {
    let report = Config::from_yaml(text).expect("valid YAML").check();
    (report.diagnostics().iter())
        .map(|found| {
            assert!(found.position().is_some(), "no position: {found}");
            (
                found.kind().clone(),
                found.path().to_owned(),
                found.severity(),
            )
        })
        .collect()
}

#[test]
fn reads_classifiers_from_yaml_and_json() {
    let yaml = Config::from_yaml(EVENTS).expect("valid YAML");
    let classifier = &yaml.mapper.as_ref().expect("mapper section").classifiers[0];
    assert_eq!(classifier.source, SourceEntry::From("message".into()));
    assert_eq!(classifier.fields, ["code", "level"]);
    let patterns: Vec<_> = (classifier.rules.iter())
        .map(|rule| (rule.pattern.as_deref(), rule.when.is_some()))
        .collect();
    assert_eq!(
        patterns,
        [
            (Some("disk full"), false),
            (Some("timeout"), true),
            (None, true)
        ]
    );
    assert_eq!(
        classifier.rules[0].values,
        [
            ("code".to_owned(), "E-101".to_owned()),
            ("level".to_owned(), "high".to_owned())
        ]
    );
    assert_eq!(classifier.default, [("code".to_owned(), "NONE".to_owned())]);

    let json = Config::from_json(
        r#"{"mapper": {"schema": {"name": "event", "version": 1},
            "classifiers": [{"from": "message", "via": ["trim"], "fields": ["code", "level"],
                "rules": [
                    {"pattern": "disk full", "values": {"code": "E-101", "level": "high"}},
                    {"pattern": "timeout", "when": {"field": "service", "equals": "payment"}, "values": {"code": "E-201"}},
                    {"when": {"field": "tags", "exists": true}, "values": {"code": "E-900"}}
                ],
                "default": {"code": "NONE"}}],
            "rules": [{"target": "severity", "from": "level", "via": [{"lookup": {"table": {"high": "3"}}}]}]}}"#,
    )
    .expect("valid JSON");
    assert_eq!(json.mapper, yaml.mapper);
}

#[test]
fn fills_several_fields_from_one_rule() {
    let specs = build_yaml(EVENTS, &Registry::new()).expect("specs are built");
    let mapper = specs.mapper().expect("mapper spec");
    let map = |fields: &[(&'static str, &'static str)]| {
        let mut record = FieldRecord::new();
        for (name, value) in fields {
            record.insert(*name, *value);
        }
        let mapped = mapper.map(&record);
        let code = mapped.get("code").map(|value| match value {
            Value::Str(code) => code.to_string(),
            _ => panic!("{value:?}"),
        });
        (code, mapped.get("severity").cloned())
    };
    let code = |code: &str| Some(code.to_owned());
    assert_eq!(
        map(&[("message", " disk full ")]),
        (code("E-101"), Some(Value::Int(3)))
    );
    assert_eq!(
        map(&[("message", "timeout"), ("service", "payment")]),
        (code("E-201"), None)
    );
    assert_eq!(map(&[("message", "timeout")]), (code("NONE"), None));
    assert_eq!(map(&[]), (code("NONE"), None));
}

#[test]
fn rejects_malformed_classifiers_with_the_key_path() {
    let classifier = "mapper.classifiers[0]";
    let one_of = |keys: &[&str]| {
        LoadErrorKind::MissingOneOf(keys.iter().map(|key| (*key).to_owned()).collect())
    };
    for (from, to, kind, path) in [
        (
            "    - from: message\n      via",
            "    - via",
            one_of(&["from", "coalesce", "template"]),
            classifier.to_owned(),
        ),
        (
            "- from: message",
            "- constant: message",
            LoadErrorKind::UnknownKey("constant".into()),
            classifier.to_owned(),
        ),
        (
            "      fields: [code, level]\n",
            "",
            LoadErrorKind::MissingKey("fields".into()),
            classifier.to_owned(),
        ),
        (
            "          values: {code: E-201}\n",
            "",
            LoadErrorKind::MissingKey("values".into()),
            format!("{classifier}.rules[1]"),
        ),
        (
            "- when: {field: tags, exists: true}\n          values",
            "- values",
            one_of(&["pattern", "when"]),
            format!("{classifier}.rules[2]"),
        ),
        (
            "values: {code: E-201}",
            "values: {cod: E-201}",
            LoadErrorKind::UnknownKey("cod".into()),
            format!("{classifier}.rules[1].values"),
        ),
        (
            "default: {code: NONE}",
            "default: {severity: NONE}",
            LoadErrorKind::UnknownKey("severity".into()),
            format!("{classifier}.default"),
        ),
    ] {
        assert_eq!(
            placed(&load_error(&events(from, to))),
            (&kind, path.as_str())
        );
    }
}

#[test]
fn locates_spec_errors_of_classifiers() {
    let with_split = "[{split: {separator: ','}}]";
    for (from, to, error, path) in [
        (
            "\"timeout\"",
            "\"time(\"",
            invalid_pattern("classifier.pattern", "time("),
            "rules[1].pattern",
        ),
        (
            "fields: [code, level]",
            "fields: [code, level, level]",
            SpecError::DuplicateField("level".into()),
            "fields[2]",
        ),
        (
            "fields: [code, level]",
            "fields: [code, level, '']",
            SpecError::EmptyFieldName,
            "fields[2]",
        ),
        (
            "- from: message",
            "- coalesce: []",
            invalid_argument("coalesce.from", ""),
            "coalesce",
        ),
        (
            "- from: message",
            "- template: '{message'",
            invalid_argument("template", "{message"),
            "template",
        ),
        (
            "[trim]",
            with_split,
            invalid_argument("split.index", ""),
            "via[0].split",
        ),
        (
            "equals: payment",
            "matches: 'pay('",
            invalid_pattern("when.matches", "pay("),
            "rules[1].when.matches",
        ),
    ] {
        let err = build_error(&events(from, to), &Registry::new());
        let path = format!("mapper.classifiers[0].{path}");
        assert_eq!(placed(&err), (&spec(error), path.as_str()), "{to}");
    }
    let empty = "schemas: [{name: a, version: 1, fields: [{name: x, type: string}]}]\nmapper:\n  schema: {name: a, version: 1}\n  classifiers:\n    - {from: y, fields: [x], rules: []}\n";
    assert_eq!(
        placed(&build_error(empty, &Registry::new())),
        (
            &spec(invalid_argument("classifier.rules", "")),
            "mapper.classifiers[0].rules"
        )
    );
}

#[test]
fn checks_the_fields_of_classifiers() {
    assert_eq!(diagnostics(EVENTS), []);
    let path = |path: &str| format!("mapper.classifiers[0].{path}");
    let error = Severity::Error;
    assert_eq!(
        diagnostics(&events(
            "service: /service,",
            "service: /service, level: /level,"
        )),
        [(
            DiagnosticKind::ClassifiedParserField("level".into()),
            path("fields[1]"),
            error
        )]
    );
    assert_eq!(
        diagnostics(&events("- from: message", "- coalesce: [message, text]")),
        [(
            DiagnosticKind::UnknownSourceField("text".into()),
            path("coalesce[1]"),
            error
        )]
    );
    assert_eq!(
        diagnostics(&events("field: service,", "field: code,"))[1..],
        [(
            DiagnosticKind::UnknownSourceField("code".into()),
            path("rules[1].when.field"),
            error
        )]
    );
    assert_eq!(
        diagnostics(&events("- from: message", "- template: '{message}{tags}'")),
        [(
            DiagnosticKind::ListSourceInClassifier("tags".into()),
            path("template"),
            error
        )]
    );
    assert_eq!(
        diagnostics(&events("exists: true", "equals: gift")),
        [(
            DiagnosticKind::ListSourceInClassifier("tags".into()),
            path("rules[2].when.field"),
            error
        )]
    );
    assert_eq!(
        diagnostics(&events(
            "fields: [code, level]",
            "fields: [code, level, team]"
        )),
        [(
            DiagnosticKind::UnreadField("team".into()),
            path("fields[2]"),
            Severity::Warning
        )]
    );
}

#[test]
fn traces_a_field_to_its_classifier() {
    let specs = build_yaml(EVENTS, &Registry::new()).expect("specs are built");
    let lineage = specs.lineage().expect("lineage");
    let [classifier] = lineage.classifiers() else {
        panic!("{:?}", lineage.classifiers());
    };
    assert_eq!(classifier.fields(), ["code", "level"]);
    assert_eq!(classifier.ops(), ["trim"]);
    let reads: Vec<_> = (classifier.reads().iter().chain(classifier.tested()))
        .map(|read| (read.field(), read.origin()[0].path(), read.classifier()))
        .collect();
    assert_eq!(
        reads,
        [
            ("message", "/message", None),
            ("service", "/service", None),
            ("tags", "/tags/-", None)
        ]
    );
    let origins: Vec<_> = (lineage.fields().iter())
        .map(|field| {
            let read = &field.reads()[0];
            (field.name(), read.classifier(), read.origin().len())
        })
        .collect();
    assert_eq!(
        origins,
        [
            ("id", None, 1),
            ("code", Some(0), 0),
            ("severity", Some(0), 0)
        ]
    );
}

#[test]
fn digests_tell_classifiers_apart() {
    let changes = [
        ("from: message", "from: message"),
        ("from: message", "coalesce: [message]"),
        ("from: message", "template: message"),
        ("via: [trim]", "via: [lowercase]"),
        ("fields: [code, level]", "fields: [level, code]"),
        ("\"timeout\"", "\"time ?out\""),
        ("equals: payment", "equals: mail"),
        ("code: E-201", "code: E-202"),
        ("code: E-201", "level: E-201"),
        ("default: {code: NONE}", "default: {level: NONE}"),
        ("      default: {code: NONE}\n", ""),
    ];
    let digests: std::collections::BTreeSet<_> = changes
        .iter()
        .map(|(from, to)| {
            let specs = build_yaml(&events(from, to), &Registry::new()).expect("specs are built");
            specs.digest().to_owned()
        })
        .collect();
    assert_eq!(digests.len(), changes.len());
}
