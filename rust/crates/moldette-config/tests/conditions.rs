mod common;

use common::{build_error, build_yaml, invalid_argument, placed, spec};
use moldette_config::{
    Config, DiagnosticKind, LoadErrorKind, Registry, Severity, SourceEntry, TestEntry,
};
use moldette_core::{FieldRecord, PatternErrorKind, SpecError, Value};

const PAYMENTS: &str = r#"schemas:
  - name: payment
    version: 1
    fields:
      - {name: id, type: string, required: true}
      - {name: amount, type: float}
      - {name: retry_after, type: int}
      - {name: tags, type: string, list: true}
parser:
  format: json
  fields:
    id: /id
    kind: /kind
    status: /status
    refunded: /refund/amount
    charged: /charge/amount
    retry: /retry_after
    tags: /tags/-
mapper:
  schema: {name: payment, version: 1}
  rules:
    - {target: amount, from: refunded, when: {field: kind, equals: refund}}
    - {target: amount, from: charged, when: {field: kind, in: [charge, capture]}}
    - {target: amount, constant: "0"}
    - {target: retry_after, from: retry, when: {field: status, matches: "^5"}}
    - {target: tags, from: tags, when: {field: tags, exists: true}}
resp:
  schema: {name: payment, version: 1}
"#;

fn payments(rules: &str) -> String {
    let (head, _) = PAYMENTS.split_once("  rules:\n").expect("rules");
    format!("{head}  rules:\n{rules}resp:\n  schema: {{name: payment, version: 1}}\n")
}

#[test]
fn reads_the_condition_of_a_rule_from_yaml_and_json() {
    let yaml = Config::from_yaml(PAYMENTS).expect("valid YAML");
    let rules = &yaml.mapper.as_ref().expect("mapper section").rules;
    let read: Vec<_> = rules
        .iter()
        .map(|rule| {
            let when = rule.when.as_ref();
            (
                rule.target.as_str(),
                when.map(|when| (when.field.as_str(), &when.test)),
            )
        })
        .collect();
    assert_eq!(
        read,
        [
            (
                "amount",
                Some(("kind", &TestEntry::Equals("refund".into())))
            ),
            (
                "amount",
                Some((
                    "kind",
                    &TestEntry::In(vec!["charge".into(), "capture".into()])
                ))
            ),
            ("amount", None),
            (
                "retry_after",
                Some(("status", &TestEntry::Matches("^5".into())))
            ),
            ("tags", Some(("tags", &TestEntry::Exists(true)))),
        ]
    );
    assert_eq!(rules[2].source, SourceEntry::Constant("0".into()));

    let json = Config::from_json(
        r#"{"mapper": {"schema": {"name": "payment", "version": 1}, "rules": [
            {"target": "amount", "from": "refunded", "when": {"field": "kind", "equals": "refund"}},
            {"target": "amount", "from": "charged", "when": {"field": "kind", "in": ["charge", "capture"]}},
            {"target": "amount", "constant": "0"},
            {"target": "retry_after", "from": "retry", "when": {"field": "status", "matches": "^5"}},
            {"target": "tags", "from": "tags", "when": {"field": "tags", "exists": true}}
        ]}}"#,
    )
    .expect("valid JSON");
    assert_eq!(json.mapper, yaml.mapper);
}

#[test]
fn rejects_a_condition_without_a_field_or_with_other_than_one_test() {
    let error = |when: &str| {
        let text = format!(
            "mapper:\n  schema: {{name: payment, version: 1}}\n  rules:\n    - target: amount\n      from: charged\n      when: {when}\n"
        );
        let err = Config::from_yaml(&text).expect_err("configuration is rejected");
        (err.kind().clone(), err.path().to_owned())
    };
    let when = "mapper.rules[0].when".to_owned();
    assert_eq!(
        error("{equals: refund}"),
        (LoadErrorKind::MissingKey("field".into()), when.clone())
    );
    assert_eq!(
        error("{field: kind}"),
        (
            LoadErrorKind::MissingOneOf(vec![
                "equals".into(),
                "in".into(),
                "matches".into(),
                "exists".into()
            ]),
            when.clone()
        )
    );
    assert_eq!(
        error("{field: kind, equals: refund, exists: true}"),
        (
            LoadErrorKind::ConflictingKeys("equals".into(), "exists".into()),
            when.clone()
        )
    );
    assert_eq!(
        error("{field: kind, equal: refund}"),
        (LoadErrorKind::UnknownKey("equal".into()), when)
    );
}

#[test]
fn maps_with_the_first_rule_whose_condition_holds() {
    let specs = build_yaml(PAYMENTS, &Registry::new()).expect("specs are built");
    assert!(specs.report().diagnostics().is_empty());
    let mapper = specs.mapper().expect("mapper spec");
    let amount = |fields: &[(&str, &str)]| {
        let mut record = FieldRecord::new();
        for &(name, value) in fields {
            record.insert(name, value);
        }
        let mapped = mapper.map(&record).into_owned();
        (
            mapped.get("amount").cloned(),
            mapped.get("retry_after").cloned(),
        )
    };
    assert_eq!(
        amount(&[("kind", "refund"), ("refunded", "5.5"), ("charged", "9")]),
        (Some(Value::Float(5.5)), None)
    );
    assert_eq!(
        amount(&[("kind", "capture"), ("charged", "9"), ("status", "503")]),
        (Some(Value::Float(9.0)), None)
    );
    assert_eq!(
        amount(&[("kind", "void"), ("status", "503"), ("retry", "30")]),
        (Some(Value::Float(0.0)), Some(Value::Int(30)))
    );
    assert_eq!(
        amount(&[("status", "200"), ("retry", "30")]),
        (Some(Value::Float(0.0)), None)
    );
}

#[test]
fn locates_spec_errors_of_conditions() {
    let cases = [
        (
            "    - {target: amount, constant: \"0\"}\n    - {target: id, from: id}\n    - {target: amount, from: charged, when: {field: kind, equals: charge}}\n",
            spec(SpecError::DuplicateRule("amount".into())),
            "mapper.rules[2].target",
        ),
        (
            "    - {target: amount, from: refunded, when: {field: kind, equals: refund}}\n    - {target: amount, from: charged}\n    - {target: amount, constant: \"0\"}\n",
            spec(SpecError::DuplicateRule("amount".into())),
            "mapper.rules[2].target",
        ),
        (
            "    - {target: amount, from: charged, when: {field: kind, in: []}}\n",
            spec(invalid_argument("when.in", "")),
            "mapper.rules[0].when.in",
        ),
        (
            "    - {target: retry_after, from: retry, when: {field: status, matches: \"^5\"}}\n    - {target: amount, from: charged, when: {field: kind, matches: \"(\"}}\n",
            spec(SpecError::InvalidPattern {
                name: "when.matches".into(),
                pattern: "(".into(),
                kind: PatternErrorKind::Syntax,
            }),
            "mapper.rules[1].when.matches",
        ),
    ];
    for (rules, kind, path) in cases {
        let err = build_error(&payments(rules), &Registry::new());
        assert_eq!(placed(&err), (&kind, path), "{rules}");
    }
    let err = build_error(
        &payments(
            "    - {target: amount, constant: \"0\"}\n    - {target: amount, from: charged}\n",
        ),
        &Registry::new(),
    );
    assert_eq!(
        err.to_string(),
        "mapper.rules[1].target: field `amount` has a rule after a rule without `when` at line 23, column 16"
    );
}

#[test]
fn checks_the_field_a_condition_tests() {
    let report = |rules: &str| {
        let config = Config::from_yaml(&payments(rules)).expect("valid YAML");
        config
            .check()
            .diagnostics()
            .iter()
            .map(|diagnostic| {
                (
                    diagnostic.kind().clone(),
                    diagnostic.severity(),
                    diagnostic.path().to_owned(),
                    diagnostic.position().map(|p| (p.line(), p.column())),
                )
            })
            .collect::<Vec<_>>()
    };
    let every_field = "    - {target: id, from: id}\n    - {target: amount, coalesce: [refunded, charged]}\n    - {target: retry_after, from: retry}\n";

    let unread = |name: &str| (DiagnosticKind::UnreadField(name.into()), Severity::Warning);
    let kinds = |rules: &str| -> Vec<_> {
        report(rules)
            .into_iter()
            .map(|(kind, severity, ..)| (kind, severity))
            .collect()
    };
    assert_eq!(kinds(every_field), [unread("kind"), unread("status")]);
    let tested = format!(
        "{every_field}    - {{target: tags, from: tags, when: {{field: kind, equals: refund}}}}\n"
    );
    assert_eq!(kinds(&tested), [unread("status")]);

    let unknown = format!(
        "{every_field}    - {{target: tags, from: tags, when: {{field: knd, exists: false}}}}\n"
    );
    assert_eq!(
        report(&unknown).last(),
        Some(&(
            DiagnosticKind::UnknownSourceField("knd".into()),
            Severity::Error,
            "mapper.rules[3].when.field".to_owned(),
            Some((25, 48))
        ))
    );

    let list = "    - {target: id, from: id}\n    - {target: retry_after, from: retry}\n    - {target: amount, constant: \"1\", when: {field: tags, matches: gift}}\n    - {target: amount, coalesce: [refunded, charged]}\n    - {target: tags, from: tags, when: {field: tags, exists: true}}\n";
    let found = report(list);
    assert_eq!(
        found.last(),
        Some(&(
            DiagnosticKind::ListSourceInCondition {
                field: "amount".into(),
                source: "tags".into()
            },
            Severity::Error,
            "mapper.rules[2].when.field".to_owned(),
            Some((24, 53))
        ))
    );
    assert_eq!(
        found
            .iter()
            .filter(|(_, severity, ..)| *severity == Severity::Error)
            .count(),
        1
    );
    assert_eq!(
        found.last().map(|(kind, ..)| kind.to_string()),
        Some(
            "the condition of field `amount` tests the text of parser field `tags`, which gives a list"
                .to_owned()
        )
    );
}

#[test]
fn traces_each_rule_of_a_field_with_its_condition() {
    let specs = build_yaml(PAYMENTS, &Registry::new()).expect("specs are built");
    let lineage = specs.lineage().expect("mapper section");
    let traced: Vec<_> = lineage
        .fields()
        .iter()
        .map(|field| {
            let reads: Vec<_> = field.reads().iter().map(|read| read.field()).collect();
            let when = field.when().map(|when| {
                let origin: Vec<_> = when.origin().iter().map(|path| path.path()).collect();
                (when.field(), when.test().clone(), origin)
            });
            (field.name(), reads, when)
        })
        .collect();
    assert_eq!(
        traced,
        [
            ("id", vec!["id"], None),
            (
                "amount",
                vec!["refunded"],
                Some(("kind", TestEntry::Equals("refund".into()), vec!["/kind"]))
            ),
            (
                "amount",
                vec!["charged"],
                Some((
                    "kind",
                    TestEntry::In(vec!["charge".into(), "capture".into()]),
                    vec!["/kind"]
                ))
            ),
            ("amount", vec![], None),
            (
                "retry_after",
                vec!["retry"],
                Some(("status", TestEntry::Matches("^5".into()), vec!["/status"]))
            ),
            (
                "tags",
                vec!["tags"],
                Some(("tags", TestEntry::Exists(true), vec!["/tags/-"]))
            ),
        ]
    );
    assert_eq!(
        lineage
            .field("amount")
            .map(|field| field.reads()[0].field()),
        Some("refunded")
    );
}

#[test]
fn digests_rules_that_differ_in_their_condition_differently() {
    let digest = |rules: &str| {
        build_yaml(&payments(rules), &Registry::new())
            .expect("specs are built")
            .digest()
            .to_owned()
    };
    let rule = |when: &str| format!("    - {{target: amount, from: charged{when}}}\n");
    let conditions = [
        "",
        ", when: {field: kind, equals: charge}",
        ", when: {field: kind, equals: capture}",
        ", when: {field: status, equals: charge}",
        ", when: {field: kind, in: [charge]}",
        ", when: {field: kind, in: [charge, capture]}",
        ", when: {field: kind, matches: charge}",
        ", when: {field: kind, exists: true}",
        ", when: {field: kind, exists: false}",
    ];
    let digests: Vec<_> = conditions.iter().map(|when| digest(&rule(when))).collect();
    for (i, first) in digests.iter().enumerate() {
        for second in &digests[i + 1..] {
            assert_ne!(first, second);
        }
    }
}
