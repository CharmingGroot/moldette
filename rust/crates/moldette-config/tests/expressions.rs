mod common;

use common::{build_yaml, location};
use moldette_config::{
    Config, DiagnosticKind, LineageCondition, LineageRead, LineageSource, LoadErrorKind, Registry,
    Severity,
};
use moldette_core::{ExpressionErrorKind, SpecError};

const ORDERS: &str = r#"schemas:
  - name: order
    version: 1
    fields:
      - {name: id, type: string, required: true}
      - {name: total, type: float}
      - {name: team, type: string}
parser:
  format: json
  fields: {id: /id, price: /price, amount: /amount, region: /region, skus: /items/-/sku}
mapper:
  schema: {name: order, version: 1}
  classifiers:
    - from: region
      fields: [team]
      rules:
        - {when: region == "eu", values: {team: west}}
        - {when: region == "kr", values: {team: east}}
  rules:
    - {target: id, from: id}
    - target: total
      expr: float(price) ?? float(amount)
      when:
        any:
          - {field: price, exists: true}
          - exists(skus) && team == "west"
    - {target: team, from: team}
resp:
  schema: {name: order, version: 1}
"#;

fn changed(from: &str, to: &str) -> String {
    assert!(ORDERS.contains(from), "{from}");
    ORDERS.replacen(from, to, 1)
}

#[test]
fn locates_a_rejected_expression() {
    for (from, to, path) in [
        ("float(price) ??", "price ??", "mapper.rules[1].expr"),
        (
            "exists(skus) && team",
            "exists(skus) + team",
            "mapper.rules[1].when.any[1]",
        ),
        (
            "region == \"kr\"",
            "region",
            "mapper.classifiers[0].rules[1].when",
        ),
    ] {
        let text = changed(from, to);
        let err = build_yaml(&text, &Registry::new()).expect_err("expression is rejected");
        let (kind, found, position) = location(&err);
        assert_eq!(found, path);
        assert!(position.is_some(), "{path}");
        let LoadErrorKind::Spec(SpecError::InvalidExpression { error, .. }) = kind else {
            panic!("{kind:?}");
        };
        assert_eq!(error.kind(), ExpressionErrorKind::Type, "{path}");
    }
}

#[test]
fn checks_the_fields_an_expression_reads() {
    for (from, to, expected) in [
        (
            "float(price) ??",
            "float(cost) ??",
            DiagnosticKind::UnknownSourceField("cost".into()),
        ),
        (
            "float(price) ??",
            "float(skus) ??",
            DiagnosticKind::ListSourceInExpression {
                field: "total".into(),
                source: "skus".into(),
            },
        ),
        (
            "exists(skus) &&",
            "skus == \"A\" &&",
            DiagnosticKind::ListSourceInCondition {
                field: "total".into(),
                source: "skus".into(),
            },
        ),
        (
            "region == \"kr\"",
            "skus == \"A\"",
            DiagnosticKind::ListSourceInClassifier("skus".into()),
        ),
    ] {
        let config = Config::from_yaml(&changed(from, to)).expect("valid YAML");
        let report = config.check();
        let [found] = report.diagnostics() else {
            panic!("{to}: {report:?}");
        };
        assert_eq!(found.kind(), &expected);
        assert_eq!(found.severity(), Severity::Error);
        assert!(found.position().is_some(), "{to}");
    }
}

#[test]
fn warns_about_a_field_before_the_last_fallback_of_a_converted_field() {
    let kinds = |text: &str| -> Vec<_> {
        let report = Config::from_yaml(text).expect("valid YAML").check();
        let found = report.diagnostics().iter();
        found.map(|found| found.kind().clone()).collect()
    };
    let warning = DiagnosticKind::FieldBeforeFallback("total".into());
    let expression = "float(price) ?? float(amount)";
    assert_eq!(kinds(ORDERS), []);
    assert_eq!(
        kinds(&changed(expression, "price ?? amount")),
        std::slice::from_ref(&warning)
    );
    assert_eq!(
        kinds(&changed(expression, "trim(price) ?? amount ?? \"0\"")),
        [warning]
    );
    assert_eq!(kinds(&changed(expression, "trim(price) ?? amount")), []);
    let text = changed(expression, "price ?? amount");
    assert_eq!(kinds(&text.replace("type: float", "type: string")), []);
}

#[test]
fn warns_about_exists_of_a_column_that_can_be_empty() {
    let text = r#"schemas:
  - name: order
    version: 1
    fields: [{name: sent, type: bool}, {name: team, type: string}]
parser:
  format: delimited
  delimiter: ","
  fields: {region: "0", sent_at: "1", note: "2"}
mapper:
  schema: {name: order, version: 1}
  classifiers:
    - from: region
      fields: [team]
      rules:
        - {when: {field: note, exists: false}, values: {team: west}}
        - {when: {any: [exists(note), region == "kr"]}, values: {team: east}}
  rules:
    - {target: sent, expr: 'exists(sent_at) && note != "test"', when: {field: team, exists: true}}
    - {target: team, from: team}
resp:
  schema: {name: order, version: 1}
"#;
    let found = |text: &str| -> Vec<_> {
        let report = Config::from_yaml(text).expect("valid YAML").check();
        assert!(!report.has_errors(), "{report:?}");
        (report.diagnostics().iter())
            .map(|found| {
                let line = found.position().expect("a position").line();
                (found.kind().clone(), found.path().to_owned(), line)
            })
            .collect()
    };
    let warning = |field: &str, path: &str, line| {
        let kind = DiagnosticKind::ExistsOfEmptyColumn(field.into());
        (kind, path.to_owned(), line)
    };
    assert_eq!(
        found(text),
        [
            warning("note", "mapper.classifiers[0].rules[0].when.field", 15),
            warning("note", "mapper.classifiers[0].rules[1].when.any[0]", 16),
            warning("sent_at", "mapper.rules[0].expr", 18),
        ]
    );

    let delimited = "format: delimited\n  delimiter: \",\"\n";
    for keys in [
        format!("{delimited}  empty_as_none: true\n"),
        format!("{delimited}  none_values: [\"-\"]\n"),
        "format: kv\n  pair_delimiter: \" \"\n  key_value_delimiter: \"=\"\n".to_owned(),
    ] {
        assert_eq!(found(&text.replace(delimited, &keys)), []);
    }
}

#[test]
fn traces_the_fields_of_expressions() {
    let specs = build_yaml(ORDERS, &Registry::new()).expect("specs are built");
    let lineage = specs.lineage().expect("lineage");
    let names = |reads: &[LineageRead]| -> Vec<String> {
        reads.iter().map(|read| read.field().to_owned()).collect()
    };
    let total = &lineage.fields()[1];
    let text = "float(price) ?? float(amount)".to_owned();
    assert_eq!(total.source(), &LineageSource::Expression(text));
    assert_eq!(names(total.reads()), ["price", "amount"]);
    let Some(LineageCondition::Any(conditions)) = total.when() else {
        panic!("{:?}", total.when());
    };
    let LineageCondition::Expression(expression) = &conditions[1] else {
        panic!("{conditions:?}");
    };
    assert_eq!(expression.text(), "exists(skus) && team == \"west\"");
    assert_eq!(names(expression.reads()), ["skus", "team"]);
    assert_eq!(expression.reads()[1].classifier(), Some(0));
    assert_eq!(names(lineage.classifiers()[0].tested()), ["region"]);
}

#[test]
fn digests_tell_expressions_apart() {
    let digest = |text: &str| {
        build_yaml(text, &Registry::new())
            .expect("specs are built")
            .digest()
            .to_owned()
    };
    let texts = [
        ORDERS.to_owned(),
        changed("float(price) ??", "float(amount) ??"),
        changed("team == \"west\"", "team == \"east\""),
        changed("expr: float(price) ?? float(amount)", "from: price"),
    ];
    for (i, text) in texts.iter().enumerate() {
        for other in &texts[i + 1..] {
            assert_ne!(digest(text), digest(other));
        }
    }
}
