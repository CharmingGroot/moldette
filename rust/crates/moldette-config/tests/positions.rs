mod common;

use common::{ORDER_SCHEMA, build_error, location};
use moldette_config::{Config, LoadError, Registry};

const ORDERS: &str = r#"schemas:
  - name: order
    version: 1
    fields:
      - {name: id, type: string}
      - {name: total, type: float}
parser:
  format: json
  fields: {id: /id, total: /total}
mapper:
  schema: {name: order, version: 1}
  rules:
    - {target: total, from: total, via: [trim, {extract: {pattern: '^(.+)$'}}]}
"#;

fn error(from: &str, to: &str) -> LoadError {
    assert!(ORDERS.contains(from), "{from}");
    build_error(&ORDERS.replacen(from, to, 1), &Registry::new())
}

#[test]
fn build_errors_have_the_position_of_the_node_at_their_path() {
    for (from, to, message) in [
        (
            "target: total",
            "target: amount",
            "mapper.rules[0].target: field `amount` is not in the output schema at line 13, column 16",
        ),
        (
            "total: /total",
            "total: total",
            "parser.fields.total: path `total` is not valid at line 9, column 28; a path is a JSON Pointer, such as `/id`",
        ),
        (
            "'^(.+)$'",
            "'^.+$'",
            "mapper.rules[0].via[1].extract.pattern: argument `extract.pattern` has pattern `^.+$`: needs exactly one capture group; `(?:...)` groups without capturing at line 13, column 68",
        ),
        (
            "name: total,",
            "name: id,",
            "schemas[0].fields[1].name: field `id` is declared more than once at line 6, column 16",
        ),
    ] {
        assert_eq!(error(from, to).to_string(), message);
    }
}

#[test]
fn keys_with_a_dot_or_a_bracket_are_found_by_their_path() {
    let text = ORDERS.replacen("{id: /id,", "{a.b: /id, id: /id, 'x[0]': id,", 1);
    let err = build_error(&text, &Registry::new());
    assert_eq!(err.path(), "parser.fields.x[0]");
    assert_eq!(
        err.position().map(|p| (p.line(), p.column())),
        Some((9, 39))
    );
}

#[test]
fn a_configuration_changed_after_reading_has_no_position() {
    let text = format!(
        "{ORDER_SCHEMA}mapper:\n  schema: {{name: order, version: 1}}\n  rules:\n    - {{target: id, from: id}}\n    - {{target: discount, from: discount}}\n"
    );
    let read = Config::from_yaml(&text).expect("valid YAML");
    let err = read.build(&Registry::new()).expect_err("rejected");
    assert_eq!(
        (err.path(), location(&err).2),
        ("mapper.rules[1].target", Some((13, 16)))
    );
    let copy = read.clone().build(&Registry::new()).expect_err("rejected");
    assert_eq!(copy, err);

    let mut changed = read;
    changed
        .mapper
        .as_mut()
        .expect("mapper section")
        .rules
        .remove(0);
    let err = changed.build(&Registry::new()).expect_err("rejected");
    assert_eq!(
        (err.path(), err.position()),
        ("mapper.rules[0].target", None)
    );
}

#[test]
fn json_configurations_have_no_positions() {
    let err = Config::from_json(r#"{"parser": {"format": "json", "fields": {"id": "id"}}}"#)
        .expect("valid JSON")
        .build(&Registry::new())
        .expect_err("rejected");
    assert_eq!((err.path(), err.position()), ("parser.fields.id", None));
}
