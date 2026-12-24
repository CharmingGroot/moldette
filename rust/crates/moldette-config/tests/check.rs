mod common;

use common::{
    DEPRECATED_FIELDS, FIXED_ORDERS, NO_RULES, ORDER_SCHEMA, build_error, build_yaml, location,
};
use moldette_config::{Config, DiagnosticKind, LoadErrorKind, Registry, Report, Severity};

type Located<'r> = (DiagnosticKind, Severity, &'r str, Option<(usize, usize)>);

fn diagnostics(report: &Report) -> Vec<Located<'_>> {
    report
        .diagnostics()
        .iter()
        .map(|diagnostic| {
            (
                diagnostic.kind().clone(),
                diagnostic.severity(),
                diagnostic.path(),
                diagnostic.position().map(|p| (p.line(), p.column())),
            )
        })
        .collect()
}

fn check_yaml(text: &str) -> Report {
    Config::from_yaml(text).expect("valid YAML").check()
}

#[test]
fn access_log_fixtures_report_only_the_deprecated_field_they_map() {
    for (config, position) in [
        (
            Config::from_yaml(include_str!("fixtures/nginx_access.yaml")).expect("valid YAML"),
            Some((14, 9)),
        ),
        (
            Config::from_json(include_str!("fixtures/nginx_access.json")).expect("valid JSON"),
            None,
        ),
    ] {
        let expected = [(
            DiagnosticKind::DeprecatedField("referer".into()),
            Severity::Warning,
            "schemas[0].fields[9]",
            position,
        )];
        assert_eq!(diagnostics(&config.check()), expected);
        let specs = config.build(&Registry::new()).expect("specs are built");
        assert_eq!(diagnostics(specs.report()), expected);
    }
}

#[test]
fn reports_deprecated_fields_a_rule_or_the_parser_still_fills() {
    let deprecated = |name: &str, path, position| {
        (
            DiagnosticKind::DeprecatedField(name.into()),
            Severity::Warning,
            path,
            Some(position),
        )
    };
    let note = deprecated("note", "schemas[0].fields[2]", (7, 9));
    let channel = deprecated("channel", "mapper.rules[1].target", (19, 16));
    let specs = build_yaml(DEPRECATED_FIELDS, &Registry::new()).expect("specs are built");
    assert_eq!(diagnostics(specs.report()), [note, channel]);
    assert_eq!(
        specs.report().diagnostics()[1].to_string(),
        "mapper.rules[1].target: deprecated field `channel` is mapped at line 19, column 16"
    );
    let explicit = DEPRECATED_FIELDS.replace(
        "  rules:\n",
        "  explicit_rules: true\n  rules:\n    - {target: id, from: id}\n",
    );
    assert_eq!(
        diagnostics(&check_yaml(&explicit)),
        [
            (
                DiagnosticKind::UnreadField("note".into()),
                Severity::Warning,
                "parser.fields.note",
                Some((14, 26))
            ),
            deprecated("channel", "mapper.rules[2].target", (21, 16)),
        ]
    );

    let without_parser = DEPRECATED_FIELDS.replace(
        "parser:\n  format: kv\n  pair_delimiter: \" \"\n  key_value_delimiter: \"=\"\n  fields: {id: id, note: note, total: total}\n",
        "",
    );
    assert_eq!(
        diagnostics(&check_yaml(&without_parser)),
        [deprecated("channel", "mapper.rules[1].target", (14, 16))]
    );

    let unfilled = DEPRECATED_FIELDS
        .replace("note: note, ", "")
        .replace("    - {target: channel, constant: web}\n", "");
    assert_eq!(check_yaml(&unfilled), Report::default());
}

const UNKNOWN_SOURCES: &str = r#"schemas:
  - name: order
    version: 1
    fields:
      - {name: id, type: string, required: true}
      - {name: amount, type: float}
      - {name: status, type: string}
parser:
  format: delimited
  delimiter: ","
  fields: {order_id: "0", total: "1", state: "2"}
mapper:
  schema: {name: order, version: 1}
  rules:
    - {target: id, from: order_no, fallback: order_id}
    - {target: amount, coalesce: [total, sum], fallback: amont}
    - {target: status, from: state}
"#;

#[test]
fn rejects_sources_the_parser_never_outputs() {
    let unknown = |name: &str| DiagnosticKind::UnknownSourceField(name.into());
    assert_eq!(
        diagnostics(&check_yaml(UNKNOWN_SOURCES)),
        [
            (
                unknown("order_no"),
                Severity::Error,
                "mapper.rules[0].from",
                Some((15, 26))
            ),
            (
                unknown("sum"),
                Severity::Error,
                "mapper.rules[1].coalesce[1]",
                Some((16, 42))
            ),
            (
                unknown("amont"),
                Severity::Error,
                "mapper.rules[1].fallback",
                Some((16, 58))
            ),
        ]
    );

    let err = build_error(UNKNOWN_SOURCES, &Registry::new());
    assert_eq!(
        location(&err),
        (
            &LoadErrorKind::Diagnostic(unknown("order_no")),
            "mapper.rules[0].from",
            Some((15, 26))
        )
    );
    assert_eq!(
        err.to_string(),
        "mapper.rules[0].from: the parser outputs no field `order_no` at line 15, column 26"
    );

    let fixed = UNKNOWN_SOURCES
        .replace("from: order_no", "from: order_id")
        .replace(", sum]", "]")
        .replace("fallback: amont", "fallback: total");
    let specs = build_yaml(&fixed, &Registry::new()).expect("specs are built");
    assert!(specs.report().diagnostics().is_empty());
}

#[test]
fn reports_schema_fields_without_a_source() {
    let absent_id = (
        DiagnosticKind::AbsentRequiredField("id".into()),
        Severity::Error,
        "schemas[0].fields[0]",
        Some((5, 9)),
    );
    let absent_note = (
        DiagnosticKind::AbsentField("note".into()),
        Severity::Warning,
        "schemas[0].fields[1]",
        Some((6, 9)),
    );
    let report = check_yaml(NO_RULES);
    assert!(report.has_errors());
    assert_eq!(
        diagnostics(&report),
        [absent_id.clone(), absent_note.clone()]
    );
    let err = build_error(NO_RULES, &Registry::new());
    assert_eq!(
        location(&err),
        (
            &LoadErrorKind::Diagnostic(DiagnosticKind::AbsentRequiredField("id".into())),
            "schemas[0].fields[0]",
            Some((5, 9))
        )
    );

    let optional = NO_RULES.replace(", required: true", "");
    let specs = build_yaml(&optional, &Registry::new()).expect("specs are built");
    assert!(!specs.report().has_errors());
    assert_eq!(
        diagnostics(specs.report()),
        [
            (
                DiagnosticKind::AbsentField("id".into()),
                Severity::Warning,
                "schemas[0].fields[0]",
                Some((5, 9))
            ),
            absent_note,
        ]
    );

    let explicit =
        format!("{NO_RULES}  explicit_rules: true\n  rules: [{{target: amount, from: amount}}]\n");
    assert_eq!(diagnostics(&check_yaml(&explicit)), [absent_id]);

    let declared = NO_RULES.replace("{amount: amount}", "{id: id, note: note, amount: amount}");
    assert_eq!(check_yaml(&declared), Report::default());
}

#[test]
fn reports_parser_fields_no_rule_reads_across_bodies() {
    let config = include_str!("fixtures/order_bodies.yaml");
    let specs = build_yaml(config, &Registry::new()).expect("specs are built");
    assert_eq!(
        diagnostics(specs.report()),
        [
            (
                DiagnosticKind::UnreadField("channel".into()),
                Severity::Warning,
                "parser.fields.channel",
                Some((10, 30))
            ),
            (
                DiagnosticKind::UnreadField("note".into()),
                Severity::Warning,
                "parser.bodies[0].fields.note",
                Some((14, 33))
            ),
        ]
    );
}

#[test]
fn rejects_resp_schemas_other_than_the_mapper_schema() {
    let config = r#"schemas:
  - {name: order, version: 1, fields: [{name: id, type: string}]}
  - {name: order, version: 2, fields: [{name: id, type: string}]}
mapper:
  schema: {name: order, version: 1}
resp:
  schema: {name: order, version: 2}
"#;
    let mismatch = |version| DiagnosticKind::SchemaMismatch {
        name: "order".into(),
        version,
    };
    let report = check_yaml(config);
    assert_eq!(
        diagnostics(&report),
        [(mismatch(1), Severity::Error, "resp.schema", Some((7, 11)))]
    );
    let message = "resp.schema: the mapper maps to schema `order` version 1 at line 7, column 11";
    assert_eq!(report.diagnostics()[0].to_string(), message);
    assert_eq!(build_error(config, &Registry::new()).to_string(), message);

    let json = Config::from_json(
        r#"{"schemas": [{"name": "order", "version": 1, "fields": []}, {"name": "order", "version": 2, "fields": []}],
           "mapper": {"schema": {"name": "order", "version": 2}},
           "resp": {"schema": {"name": "order", "version": 1}}}"#,
    )
    .expect("valid JSON");
    assert_eq!(
        diagnostics(&json.check()),
        [(mismatch(2), Severity::Error, "resp.schema", None)]
    );

    let same = config.replace("{name: order, version: 2}", "{name: order, version: 1}");
    assert_eq!(check_yaml(&same), Report::default());
}

#[test]
fn checks_only_the_sections_present() {
    let without_parser = format!(
        "{ORDER_SCHEMA}mapper:\n  schema: {{name: order, version: 1}}\n  rules:\n    - {{target: id, from: order_no, fallback: number}}\n"
    );
    assert_eq!(check_yaml(&without_parser), Report::default());

    let without_mapper = format!(
        "{ORDER_SCHEMA}parser: {{format: json, fields: {{id: /id, total: /total}}}}\nresp: {{schema: {{name: order, version: 1}}}}\n"
    );
    assert_eq!(check_yaml(&without_mapper), Report::default());

    let explicit_without_parser = r#"schemas:
  - {name: order, version: 1, fields: [{name: id, type: string, required: true}]}
mapper: {schema: {name: order, version: 1}, explicit_rules: true}
"#;
    assert_eq!(
        diagnostics(&check_yaml(explicit_without_parser)),
        [(
            DiagnosticKind::AbsentRequiredField("id".into()),
            Severity::Error,
            "schemas[0].fields[0]",
            Some((2, 40))
        )]
    );

    let undefined_schema = UNKNOWN_SOURCES.replace(
        "schema: {name: order, version: 1}",
        "schema: {name: order, version: 3}",
    );
    assert_eq!(check_yaml(&undefined_schema), Report::default());
    assert!(matches!(
        build_error(&undefined_schema, &Registry::new()).kind(),
        LoadErrorKind::UnknownSchema { .. }
    ));
}

#[test]
fn checks_caller_defined_parsers_by_their_declared_fields() {
    assert_eq!(check_yaml(FIXED_ORDERS), Report::default());

    let renamed = FIXED_ORDERS.replace("from: status", "from: state");
    assert_eq!(
        diagnostics(&check_yaml(&renamed)),
        [
            (
                DiagnosticKind::UnreadField("status".into()),
                Severity::Warning,
                "parser.fields.status",
                Some((13, 35))
            ),
            (
                DiagnosticKind::UnknownSourceField("state".into()),
                Severity::Error,
                "mapper.rules[1].from",
                Some((22, 13))
            ),
        ]
    );
}

#[test]
fn rejects_references_to_undefined_schemas() {
    let registry = Registry::new();
    let err = build_error(
        "schemas:\n  - {name: order, version: 1, fields: []}\nresp:\n  schema: {name: order, version: 2}\n",
        &registry,
    );
    assert_eq!(
        location(&err),
        (
            &LoadErrorKind::UnknownSchema {
                name: "order".into(),
                version: 2
            },
            "resp.schema",
            Some((4, 11))
        )
    );
    assert_eq!(
        err.to_string(),
        "resp.schema: schema `order` version 2 is not defined at line 4, column 11"
    );

    let err = Config::from_json(r#"{"mapper": {"schema": {"name": "order", "version": 1}}}"#)
        .expect("valid JSON")
        .build(&registry)
        .expect_err("configuration is rejected");
    assert_eq!(
        location(&err),
        (
            &LoadErrorKind::UnknownSchema {
                name: "order".into(),
                version: 1
            },
            "mapper.schema",
            None
        )
    );
}

#[test]
fn rejects_schemas_defined_twice() {
    let err = build_error(
        "schemas:\n  - {name: order, version: 1, fields: []}\n  - {name: order, version: 1, fields: []}\n",
        &Registry::new(),
    );
    assert_eq!(
        location(&err),
        (
            &LoadErrorKind::DuplicateSchema {
                name: "order".into(),
                version: 1
            },
            "schemas[1]",
            Some((3, 5))
        )
    );
}

#[test]
fn rejects_list_sources_of_scalar_fields_and_their_splits() {
    let config = r#"schemas:
  - name: host
    version: 1
    fields:
      - {name: name, type: string}
      - {name: ports, type: int, list: true}
      - {name: tags, type: string, list: true}
      - {name: skus, type: string, list: true}
parser:
  format: json
  fields: {ports: /ports/-, tags: /tags/-, skus: /items/-/sku, first: /items/0/sku}
mapper:
  schema: {name: host, version: 1}
  rules:
    - {target: name, from: skus, fallback: first}
    - {target: tags, from: tags, via: [{split: {separator: ","}}]}
    - {target: skus, coalesce: [first, skus]}
"#;
    let kinds: Vec<_> = diagnostics(&check_yaml(config))
        .into_iter()
        .map(|(kind, severity, path, _)| (kind, severity, path.to_owned()))
        .collect();
    assert_eq!(
        kinds,
        [
            (
                DiagnosticKind::ListSourceOfScalarField {
                    field: "name".into(),
                    source: "skus".into(),
                },
                Severity::Error,
                "mapper.rules[0].from".to_owned(),
            ),
            (
                DiagnosticKind::SplitOfListSource {
                    field: "tags".into(),
                    source: "tags".into(),
                },
                Severity::Error,
                "mapper.rules[1].from".to_owned(),
            ),
        ]
    );
    assert!(
        build_error(config, &Registry::new())
            .to_string()
            .contains("field `name` is not a list but reads the list of parser field `skus`")
    );
}

#[test]
fn checks_the_fields_a_template_names() {
    let config = r#"schemas:
  - name: host
    version: 1
    fields:
      - {name: name, type: string}
      - {name: label, type: string}
      - {name: tags, type: string, list: true}
parser:
  format: json
  fields: {host: /host, domain: /domain, tags: /tags/-}
mapper:
  schema: {name: host, version: 1}
  rules:
    - {target: name, template: "{host}.{domain}"}
    - {target: label, template: "{host}-{zone}"}
    - {target: tags, template: "{host}:{tags}", via: [{split: {separator: ","}}]}
"#;
    assert_eq!(
        diagnostics(&check_yaml(config)),
        [
            (
                DiagnosticKind::UnknownSourceField("zone".into()),
                Severity::Error,
                "mapper.rules[1].template",
                Some((15, 33))
            ),
            (
                DiagnosticKind::ListSourceInTemplate {
                    field: "tags".into(),
                    source: "tags".into(),
                },
                Severity::Error,
                "mapper.rules[2].template",
                Some((16, 32))
            ),
        ]
    );
    let without_zone = config.replace("    - {target: label, template: \"{host}-{zone}\"}\n", "");
    assert!(
        build_error(&without_zone, &Registry::new())
            .to_string()
            .contains("the template of field `tags` names parser field `tags`, which gives a list")
    );
}

const TWO_DIGIT_YEARS: &str = r#"schemas:
  - name: order
    version: 1
    fields:
      - {name: id, type: string, required: true}
      - {name: placed_at, type: timestamp}
      - {name: shipped_at, type: timestamp}
      - {name: week, type: timestamp}
parser:
  format: delimited
  delimiter: ";"
  fields: {id: "0", placed: "1", shipped: "2", week: "3"}
mapper:
  schema: {name: order, version: 1}
  rules:
    - target: placed_at
      from: placed
      via:
        - trim
        - timestamp:
            year: 1999
            formats:
              - "[day].[month].[year]"
              - "[day].[month].[year repr:last_two]"
    - target: shipped_at
      from: shipped
      via:
        - timestamp:
            formats:
              - "[day].[month].[year repr:century][year repr:last_two]"
              - "[first [[year]-[month]-[day]] [[year repr:last_two]-[month]-[day]]]"
    - target: week
      from: week
      via:
        - timestamp:
            formats:
              - "[year base:iso_week]-W[week_number]-[weekday repr:monday]"
              - "[year base:iso_week repr:last_two]-W[week_number]-[weekday repr:monday]"
resp:
  schema: {name: order, version: 1}
"#;

#[test]
fn warns_about_timestamp_formats_that_can_read_two_digits_of_a_year_alone() {
    let warning = |format: &str, path| {
        (
            DiagnosticKind::YearWithoutCentury(format.into()),
            Severity::Warning,
            path,
            None,
        )
    };
    let expected = [
        warning(
            "[day].[month].[year repr:last_two]",
            "mapper.rules[0].via[1].timestamp.formats[1]",
        ),
        warning(
            "[first [[year]-[month]-[day]] [[year repr:last_two]-[month]-[day]]]",
            "mapper.rules[1].via[0].timestamp.formats[1]",
        ),
        warning(
            "[year base:iso_week repr:last_two]-W[week_number]-[weekday repr:monday]",
            "mapper.rules[2].via[0].timestamp.formats[1]",
        ),
    ];
    assert_eq!(diagnostics(&check_yaml(TWO_DIGIT_YEARS)), expected);
    let specs = build_yaml(TWO_DIGIT_YEARS, &Registry::new()).expect("specs are built");
    assert_eq!(diagnostics(specs.report()), expected);
    assert_eq!(
        specs.report().diagnostics()[0].to_string(),
        "mapper.rules[0].via[1].timestamp.formats[1]: format `[day].[month].[year repr:last_two]` \
         can read the last two digits of a year without its century, which are not used as a year"
    );

    let without_mapper_schema = TWO_DIGIT_YEARS.replace("  - name: order\n", "  - name: orders\n");
    assert_eq!(
        diagnostics(&check_yaml(&without_mapper_schema)),
        expected[..]
    );
    let invalid = TWO_DIGIT_YEARS.replace("[year repr:last_two]\"", "[year repr:last_two\"");
    assert_eq!(diagnostics(&check_yaml(&invalid)), expected[1..]);
}

const UTC_NAMES: &str = r#"schemas:
  - {name: order, version: 1, fields: [{name: placed_at, type: timestamp}]}
parser: {format: json, fields: {placed: /placed}}
mapper:
  schema: {name: order, version: 1}
  rules:
    - target: placed_at
      from: placed
      via:
        - timestamp:
            formats:
              - "[year]-[month]-[day]T[hour]:[minute]:[second]"
              - "[year]-[month]-[day]T[hour]:[minute]:[second]Z"
              - "[year]-[month]-[day]T[hour]:[minute]:[second][first [[offset_hour sign:mandatory]] [ UTC]]"
            time_zone: Asia/Seoul
resp:
  schema: {name: order, version: 1}
"#;

#[test]
fn warns_about_timestamp_formats_that_read_a_name_of_utc_as_local_time() {
    let warning = |format: &str, path| {
        (
            DiagnosticKind::UtcNameWithoutOffset(format.into()),
            Severity::Warning,
            path,
            None,
        )
    };
    let expected = [
        warning(
            "[year]-[month]-[day]T[hour]:[minute]:[second]Z",
            "mapper.rules[0].via[0].timestamp.formats[1]",
        ),
        warning(
            "[year]-[month]-[day]T[hour]:[minute]:[second][first [[offset_hour sign:mandatory]] [ UTC]]",
            "mapper.rules[0].via[0].timestamp.formats[2]",
        ),
    ];
    let specs = build_yaml(UTC_NAMES, &Registry::new()).expect("specs are built");
    assert_eq!(diagnostics(specs.report()), expected);
    assert_eq!(
        specs.report().diagnostics()[0].to_string(),
        "mapper.rules[0].via[0].timestamp.formats[1]: format \
         `[year]-[month]-[day]T[hour]:[minute]:[second]Z` has `Z`, `UTC` or `GMT` as text, \
         which is read in the `time_zone` or `offset` of the op"
    );

    let zone = "            time_zone: Asia/Seoul\n";
    let with = |argument: &str| check_yaml(&UTC_NAMES.replace(zone, argument));
    assert_eq!(
        diagnostics(&with("            offset: \"+09:00\"\n")),
        expected
    );
    for argument in [
        "",
        "            offset: \"+00:00\"\n",
        "            time_zone: Etc/UTC\n",
    ] {
        assert_eq!(diagnostics(&with(argument)), [], "{argument}");
    }
}

const HIDDEN_RULES: &str = r#"schemas:
  - name: event
    version: 1
    fields:
      - {name: code, type: string}
      - {name: kind, type: string}
parser:
  format: json
  fields: {message: /m, service: /s}
mapper:
  schema: {name: event, version: 1}
  classifiers:
    - from: message
      fields: [code]
      rules:
        - {pattern: 'timeout', when: {field: service, equals: payment}, values: {code: A}}
        - {pattern: 'timeout', when: {field: service, equals: cart}, values: {code: B}}
        - {pattern: 'timeout', when: {field: service, equals: payment}, values: {code: C}}
        - {pattern: 'queue', values: {code: D}}
        - {pattern: 'queue', when: {field: service, equals: cart}, values: {code: E}}
        - {when: {field: service, exists: false}, values: {code: F}}
        - {when: {field: service, exists: false}, values: {code: G}}
        - {pattern: 'order|', when: {field: service, equals: order}, values: {code: H}}
        - {pattern: 'login|', values: {code: I}}
        - {pattern: 'disk', values: {code: J}}
        - {pattern: 'disk', values: {code: K}}
  rules:
    - target: kind
      from: message
      via:
        - trim
        - classify:
            rules:
              - {pattern: 'disk', value: disk}
              - {pattern: '(?i)disk', value: disk}
              - {pattern: 'disk', value: storage}
              - {pattern: '.*', value: other}
"#;

#[test]
fn warns_about_classification_rules_that_never_apply() {
    let repeated = |path, earlier: &str, position| {
        let kind = DiagnosticKind::RepeatedRule {
            earlier: earlier.into(),
        };
        (kind, Severity::Warning, path, position)
    };
    let expected = [
        repeated(
            "mapper.classifiers[0].rules[2]",
            "mapper.classifiers[0].rules[0]",
            Some((18, 11)),
        ),
        repeated(
            "mapper.classifiers[0].rules[4]",
            "mapper.classifiers[0].rules[3]",
            Some((20, 11)),
        ),
        repeated(
            "mapper.classifiers[0].rules[6]",
            "mapper.classifiers[0].rules[5]",
            Some((22, 11)),
        ),
        (
            DiagnosticKind::RuleForEveryText("login|".into()),
            Severity::Warning,
            "mapper.classifiers[0].rules[8].pattern",
            Some((24, 21)),
        ),
        repeated(
            "mapper.rules[0].via[1].classify.rules[2]",
            "mapper.rules[0].via[1].classify.rules[0]",
            Some((36, 17)),
        ),
    ];
    assert_eq!(diagnostics(&check_yaml(HIDDEN_RULES)), expected);
    let specs = build_yaml(HIDDEN_RULES, &Registry::new()).expect("specs are built");
    assert_eq!(diagnostics(specs.report()), expected);
    let messages: Vec<_> = (specs.report().diagnostics().iter())
        .map(ToString::to_string)
        .collect();
    assert_eq!(
        messages[0],
        "mapper.classifiers[0].rules[2]: `mapper.classifiers[0].rules[0]` always applies \
         before this rule at line 18, column 11"
    );
    assert_eq!(
        messages[3],
        "mapper.classifiers[0].rules[8].pattern: later rules with a pattern never apply, \
         as every text matches `login|` at line 24, column 21"
    );
}

#[test]
fn accepts_a_rule_for_every_text_after_the_other_patterns() {
    let last = HIDDEN_RULES
        .replace("        - {pattern: 'disk', values: {code: J}}\n", "")
        .replace(
            "        - {pattern: 'disk', values: {code: K}}\n",
            "        - {when: {field: service, equals: cart}, values: {code: K}}\n",
        );
    let report = check_yaml(&last);
    assert!(
        (report.diagnostics().iter())
            .all(|found| matches!(found.kind(), DiagnosticKind::RepeatedRule { .. })),
        "{report:?}"
    );
}
