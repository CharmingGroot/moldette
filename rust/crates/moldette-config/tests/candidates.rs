mod common;

use common::{build_error, build_yaml, invalid_argument, location, spec};
use moldette_config::{
    Config, DiagnosticKind, LineageCandidate, LineageRead, LineageSource, LoadError, LoadErrorKind,
    Registry, SourceEntry,
};
use moldette_core::{FieldRecord, Value};

const ORDERS: &str = r#"schemas:
  - name: order
    version: 1
    fields:
      - {name: id, type: string, required: true}
      - {name: quantity, type: int}
      - {name: skus, type: string, list: true}
parser:
  format: json
  fields: {id: /id, note: /note, tens: /tens, ones: /ones, items: /items/-}
mapper:
  schema: {name: order, version: 1}
  rules:
    - target: quantity
      candidates:
        - {from: note, via: [{extract: {pattern: 'qty=(\S+)'}}]}
        - template: "{tens}{ones}"
      via: [trim]
    - target: skus
      candidates:
        - from: items
        - {from: note, via: [{split: {separator: ","}}]}
resp:
  schema: {name: order, version: 1}
"#;

fn changed(from: &str, to: &str) -> String {
    assert!(ORDERS.contains(from), "{from}");
    ORDERS.replacen(from, to, 1)
}

fn load_error(text: &str) -> LoadError {
    Config::from_yaml(text).expect_err("configuration is rejected")
}

#[test]
fn reads_and_builds_candidates_with_their_own_ops() {
    let config = Config::from_yaml(ORDERS).expect("valid YAML");
    let rules = &config.mapper.as_ref().expect("mapper section").rules;
    let SourceEntry::Candidates(candidates) = &rules[0].source else {
        panic!("{:?}", rules[0].source);
    };
    assert_eq!(candidates[0].source, SourceEntry::From("note".into()));
    assert_eq!(candidates[0].via.len(), 1);
    assert_eq!(
        candidates[1].source,
        SourceEntry::Template("{tens}{ones}".into())
    );

    let specs = config.build(&Registry::new()).expect("specs are built");
    assert_eq!(specs.report().diagnostics(), []);
    let mapper = specs.mapper().expect("mapper section");
    for (note, expected) in [("qty=3", 3), ("qty=three", 12)] {
        let mut record = FieldRecord::new();
        for (name, value) in [("note", note), ("tens", "1"), ("ones", "2 ")] {
            record.insert(name, value);
        }
        let mapped = mapper.map(&record);
        assert_eq!(mapped.get("quantity"), Some(&Value::Int(expected)));
    }
}

#[test]
fn a_configuration_with_candidates_has_its_own_digest() {
    let digest = |text: &str| {
        let specs = build_yaml(text, &Registry::new()).expect("specs are built");
        specs.digest().to_owned()
    };
    let texts = [
        ORDERS.to_owned(),
        changed(
            "candidates:\n        - {from: note, via",
            "candidates:\n        - {from: id, via",
        ),
        changed("via: [trim]", "via: [trim]\n      default: \"1\""),
        changed("via: [trim]", "when: {field: id, exists: true}"),
        changed("- from: items\n", "- {from: note}\n        - from: items\n"),
    ];
    let mut digests: Vec<_> = texts.iter().map(|text| digest(text)).collect();
    digests.sort();
    digests.dedup();
    assert_eq!(digests.len(), texts.len());
}

#[test]
fn rejects_other_sources_next_to_and_inside_candidates() {
    for (from, to, kind, path) in [
        (
            "via: [trim]",
            "fallback: ones",
            LoadErrorKind::ConflictingKeys("candidates".into(), "fallback".into()),
            "mapper.rules[0]",
        ),
        (
            "via: [trim]",
            "from: ones",
            LoadErrorKind::ConflictingKeys("candidates".into(), "from".into()),
            "mapper.rules[0]",
        ),
        (
            "- from: items",
            "- coalesce: [items]",
            LoadErrorKind::UnknownKey("coalesce".into()),
            "mapper.rules[1].candidates[0]",
        ),
        (
            "- from: items",
            "- via: [trim]",
            LoadErrorKind::MissingOneOf(vec!["from".into(), "template".into()]),
            "mapper.rules[1].candidates[0]",
        ),
    ] {
        let err = load_error(&changed(from, to));
        assert_eq!((err.kind(), err.path()), (&kind, path), "{to}");
    }
}

#[test]
fn places_the_error_of_a_candidate_at_its_argument() {
    let rejected = |text: &str| build_error(text, &Registry::new());
    let empty = "schemas: [{name: a, version: 1, fields: [{name: b, type: string}]}]\n\
                 mapper: {schema: {name: a, version: 1}, rules: [{target: b, candidates: []}]}";
    assert_eq!(
        location(&rejected(empty)).0,
        &spec(invalid_argument("candidates", ""))
    );
    assert_eq!(rejected(empty).path(), "mapper.rules[0].candidates");
    for (from, to, path) in [
        (
            "{tens}{ones}",
            "{tens",
            "mapper.rules[0].candidates[1].template",
        ),
        (
            r"qty=(\S+)",
            r"qty=\S+",
            "mapper.rules[0].candidates[0].via[0].extract.pattern",
        ),
        (
            r"extract: {pattern: 'qty=(\S+)'}",
            "split: {separator: '='}",
            "mapper.rules[0].candidates[0].via[0].split",
        ),
    ] {
        assert_eq!(rejected(&changed(from, to)).path(), path);
    }
}

#[test]
fn checks_the_fields_the_candidates_read() {
    let findings = |text: &str| -> Vec<(DiagnosticKind, String)> {
        let config = Config::from_yaml(text).expect("valid YAML");
        (config.check().diagnostics().iter())
            .map(|found| (found.kind().clone(), found.path().to_owned()))
            .collect()
    };
    let list = |kind: fn(String, String) -> DiagnosticKind, field: &str| {
        kind(field.to_owned(), "items".to_owned())
    };
    assert_eq!(findings(ORDERS), []);
    assert_eq!(
        findings(&changed("- from: items", "- from: item")),
        [
            (
                DiagnosticKind::UnreadField("items".into()),
                "parser.fields.items".to_owned()
            ),
            (
                DiagnosticKind::UnknownSourceField("item".into()),
                "mapper.rules[1].candidates[0].from".to_owned()
            ),
        ]
    );
    assert_eq!(
        findings(&changed("{tens}{ones}", "{tens}{ones}{items}")),
        [(
            list(
                |field, source| DiagnosticKind::ListSourceInTemplate { field, source },
                "quantity"
            ),
            "mapper.rules[0].candidates[1].template".to_owned()
        )]
    );
    let splits = |field, source| DiagnosticKind::SplitOfListSource { field, source };
    for text in [
        changed(
            "- from: items",
            "- {from: items, via: [{split: {separator: ' '}}]}",
        ),
        changed(
            "- {from: note, via: [{split: {separator: \",\"}}]}",
            "- from: note\n      via: [{split: {separator: ','}}]",
        ),
    ] {
        assert_eq!(
            findings(&text),
            [(
                list(splits, "skus"),
                "mapper.rules[1].candidates[0].from".to_owned()
            )]
        );
    }
    let timestamp = "{timestamp: {formats: ['[year repr:last_two]-[month]-[day]']}}";
    let warned = changed(r"{extract: {pattern: 'qty=(\S+)'}}", timestamp);
    assert_eq!(
        findings(&warned)[0].1,
        "mapper.rules[0].candidates[0].via[0].timestamp.formats[0]"
    );
}

#[test]
fn traces_the_reads_and_ops_of_each_candidate() {
    let specs = build_yaml(ORDERS, &Registry::new()).expect("specs are built");
    let field = (specs.lineage()).and_then(|lineage| lineage.field("quantity"));
    let field = field.expect("field has a lineage");
    let LineageSource::Candidates(candidates) = field.source() else {
        panic!("{:?}", field.source());
    };
    fn names(reads: &[LineageRead]) -> Vec<&str> {
        reads.iter().map(LineageRead::field).collect()
    }
    let traced = |candidate: &LineageCandidate| {
        (
            candidate.source().clone(),
            names(candidate.reads()).join(","),
            candidate.ops().join(","),
        )
    };
    assert_eq!(
        candidates.iter().map(traced).collect::<Vec<_>>(),
        [
            (LineageSource::From, "note".to_owned(), "extract".to_owned()),
            (
                LineageSource::Template("{tens}{ones}".into()),
                "tens,ones".to_owned(),
                String::new()
            ),
        ]
    );
    assert_eq!(names(field.reads()), ["note", "tens", "ones"]);
    assert_eq!(field.ops(), ["trim"]);
}
