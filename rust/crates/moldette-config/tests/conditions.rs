mod common;

use common::{build_error, build_yaml, invalid_argument, placed, spec};
use moldette_config::{
    ConditionEntry, Config, DiagnosticKind, LineageCondition, LoadErrorKind, Registry, Severity,
    SourceEntry, TestEntry, ValueKind,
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
                when.map(|when| match when {
                    ConditionEntry::Test(tested) => (tested.field.as_str(), &tested.test),
                    _ => panic!("{when:?}"),
                }),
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
        (
            LoadErrorKind::MissingOneOf(vec!["field".into(), "all".into(), "any".into()]),
            when.clone()
        )
    );
    assert_eq!(
        error("{field: kind}"),
        (
            LoadErrorKind::MissingOneOf(vec![
                "equals".into(),
                "in".into(),
                "matches".into(),
                "exists".into(),
                "gt".into(),
                "gte".into(),
                "lt".into(),
                "lte".into()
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
        (LoadErrorKind::UnknownKey("equal".into()), when.clone())
    );
    for (condition, first, second) in [
        ("{field: amount, gte: 1, lt: 9}", "gte", "lt"),
        (
            "{field: kind, all: [{field: a, exists: true}]}",
            "field",
            "all",
        ),
        ("{all: [{field: a, exists: true}], gt: 1}", "all", "gt"),
        (
            "{any: [{field: a, exists: true}], via: [trim]}",
            "any",
            "via",
        ),
        ("{field: kind, via: [trim], exists: true}", "via", "exists"),
    ] {
        assert_eq!(
            error(condition),
            (
                LoadErrorKind::ConflictingKeys(first.into(), second.into()),
                when.clone()
            ),
            "{condition}"
        );
    }
    for number in ["many", "'90'", "90%", "nan", ".inf", "1e999", "", "[1]"] {
        assert_eq!(
            error(&format!("{{any: [{{field: amount, gt: {number}}}]}}")),
            (
                LoadErrorKind::TypeMismatch(ValueKind::Number),
                format!("{when}.any[0].gt")
            ),
            "{number}"
        );
    }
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
                let LineageCondition::Test(when) = when else {
                    panic!("{when:?}");
                };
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

const USAGE: &str = r#"schemas:
  - name: usage
    version: 1
    fields:
      - {name: host, type: string}
      - {name: level, type: string}
parser:
  format: json
  fields: {host: /host, region: /region, note: /note, tags: /tags/-}
mapper:
  schema: {name: usage, version: 1}
  rules:
    - target: level
      constant: high
      when:
        all:
          - {field: region, in: [east, west]}
          - any:
              - {field: note, via: [{extract: {pattern: 'cpu ([0-9.]+)%'}}], gt: 90}
              - {field: tags, exists: true}
    - {target: level, constant: normal}
resp:
  schema: {name: usage, version: 1}
"#;

fn usage(from: &str, to: &str) -> String {
    assert!(USAGE.contains(from), "{from}");
    USAGE.replacen(from, to, 1)
}

#[test]
fn nested_conditions_and_ops_decide_the_rule() {
    let specs = build_yaml(USAGE, &Registry::new()).expect("specs are built");
    assert!(specs.report().diagnostics().is_empty());
    let mapper = specs.mapper().expect("mapper spec");
    for (region, note, level) in [
        ("east", "cpu 93.5% on web-01", "high"),
        ("east", "cpu 90% on web-01", "normal"),
        ("east", "idle", "normal"),
        ("north", "cpu 99%", "normal"),
    ] {
        let mut record = FieldRecord::new();
        record.insert("region", region);
        record.insert("note", note);
        let mapped = mapper.map(&record);
        assert_eq!(
            mapped.get("level"),
            Some(&Value::Str(level.into())),
            "{region} {note}"
        );
    }
}

#[test]
fn locates_errors_inside_nested_conditions() {
    for (from, to, path) in [
        ("[east, west]", "[]", "all[0].in"),
        (
            "([0-9.]+)%",
            "[0-9]+%",
            "all[1].any[0].via[0].extract.pattern",
        ),
        (
            "- {field: tags, exists: true}",
            "- {field: region, matches: '('}",
            "all[1].any[1].matches",
        ),
        (
            "- {field: tags, exists: true}",
            "- all: []",
            "all[1].any[1].all",
        ),
        (
            "{extract: {pattern: 'cpu ([0-9.]+)%'}}",
            "{split: {separator: ' '}}",
            "all[1].any[0].via[0].split",
        ),
    ] {
        let err = build_error(&usage(from, to), &Registry::new());
        assert_eq!(
            placed(&err).1,
            format!("mapper.rules[0].when.{path}"),
            "{to}"
        );
    }
    let unknown = usage("{field: region, in", "{field: area, in");
    let list = usage("{field: tags, exists: true}", "{field: tags, equals: x}");
    for (text, kind, path) in [
        (
            unknown,
            DiagnosticKind::UnknownSourceField("area".into()),
            "all[0].field",
        ),
        (
            list,
            DiagnosticKind::ListSourceInCondition {
                field: "level".into(),
                source: "tags".into(),
            },
            "all[1].any[1].field",
        ),
    ] {
        let report = Config::from_yaml(&text).expect("valid YAML").check();
        let found = report
            .diagnostics()
            .iter()
            .find(|d| d.severity() == Severity::Error);
        let found = found.expect("an error");
        assert_eq!(
            (found.kind(), found.path()),
            (&kind, format!("mapper.rules[0].when.{path}").as_str())
        );
        assert!(found.position().is_some());
    }
    let year = usage(
        "{extract: {pattern: 'cpu ([0-9.]+)%'}}",
        "{timestamp: {formats: ['[day].[month].[year repr:last_two]']}}",
    );
    let report = Config::from_yaml(&year).expect("valid YAML").check();
    let paths: Vec<_> = report.diagnostics().iter().map(|d| d.path()).collect();
    assert_eq!(
        paths,
        ["mapper.rules[0].when.all[1].any[0].via[0].timestamp.formats[0]"]
    );
}

#[test]
fn traces_nested_conditions_with_their_ops() {
    let specs = build_yaml(USAGE, &Registry::new()).expect("specs are built");
    let field = specs.lineage().and_then(|lineage| lineage.field("level"));
    let Some(LineageCondition::All(all)) = field.and_then(|field| field.when()) else {
        panic!("{field:?}");
    };
    let [LineageCondition::Test(region), LineageCondition::Any(any)] = &all[..] else {
        panic!("{all:?}");
    };
    assert_eq!((region.field(), region.ops().len()), ("region", 0));
    let LineageCondition::Test(note) = &any[0] else {
        panic!("{any:?}");
    };
    assert_eq!(
        (note.field(), note.ops()),
        ("note", &["extract".to_owned()][..])
    );
    assert_eq!(note.origin()[0].path(), "/note");
}

#[test]
fn digests_tell_nested_conditions_apart() {
    let conditions = [
        "{field: note, equals: a}",
        "{all: [{field: note, equals: a}]}",
        "{any: [{field: note, equals: a}]}",
        "{all: [{all: [{field: note, equals: a}]}]}",
        "{field: note, via: [trim], equals: a}",
        "{field: note, via: [lowercase], equals: a}",
        "{field: note, gt: 1}",
        "{field: note, gte: 1}",
        "{field: note, lt: 1}",
        "{field: note, lte: 1}",
        "{field: note, lte: 1.0}",
        "{all: [{field: note, equals: a}, {field: region, equals: b}]}",
        "{all: [{field: note, equals: a}, {any: [{field: region, equals: b}]}]}",
    ];
    let digests: std::collections::BTreeSet<_> = conditions
        .iter()
        .map(|when| {
            let text = USAGE
                .split_once("    - target: level")
                .expect("rule")
                .0
                .to_owned()
                + &format!("    - {{target: level, constant: x, when: {when}}}\n");
            let config = Config::from_yaml(&text).expect("valid YAML");
            config
                .build(&Registry::new())
                .expect("specs are built")
                .digest()
                .to_owned()
        })
        .collect();
    assert_eq!(digests.len(), conditions.len());
}
