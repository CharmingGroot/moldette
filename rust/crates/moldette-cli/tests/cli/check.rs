use std::process::Output;

use super::{CONFIG_FIXTURES, CONFORMANCE, FIXTURES, moldette, stderr};
use serde_json::{Value, json};

fn check(path: &str) -> Output {
    moldette(&["check", path])
}

fn stdout_json(output: &Output) -> Value {
    serde_json::from_slice(&output.stdout).expect("JSON on stdout")
}

#[test]
fn prints_digest_and_lineage_of_a_valid_configuration() {
    let output = check(&format!("{CONFIG_FIXTURES}/order_api.yaml"));
    assert!(output.status.success());
    assert_eq!(stderr(&output), "");
    let printed = stdout_json(&output);
    assert!(
        printed["digest"]
            .as_str()
            .is_some_and(|digest| digest.starts_with("sha256:"))
    );
    let lineage = &printed["lineage"];
    assert_eq!(
        (&lineage["schema"], &lineage["version"]),
        (&json!("order"), &json!(1))
    );
    assert_eq!(
        lineage["fields"][2],
        json!({
            "name": "customer",
            "source": "same_name",
            "reads": [{
                "field": "customer",
                "fallback": false,
                "origin": [{"format": "json", "path": "/customer/id"}],
            }],
            "ops": [],
            "default": null,
            "when": null,
        })
    );
}

#[test]
fn prints_the_source_reads_and_ops_of_each_candidate() {
    let output = check(&format!("{CONFORMANCE}/mapper-candidates/config.yaml"));
    assert!(output.status.success());
    let field = &stdout_json(&output)["lineage"]["fields"][2];
    let read = |ops: Value| {
        json!({
            "source": "from",
            "reads": [{
                "field": "qty",
                "fallback": false,
                "origin": [{"format": "json", "path": "/qty"}],
            }],
            "ops": ops,
        })
    };
    let candidates = &field["source"]["candidates"];
    assert_eq!(candidates[0], read(json!(["split"])));
    assert_eq!(candidates[1], read(json!([])));
    assert_eq!(field["reads"].as_array().map(Vec::len), Some(3));
    assert_eq!(field["ops"], json!(["trim", "replace"]));
}

#[test]
fn prints_the_expressions_with_the_fields_they_read() {
    let output = check(&format!("{CONFORMANCE}/mapper-expr-when/config.yaml"));
    assert!(output.status.success());
    let field = &stdout_json(&output)["lineage"]["fields"][1];
    let read = |field: &str| {
        json!({
            "field": field,
            "fallback": false,
            "origin": [{"format": "json", "path": format!("/{field}")}],
        })
    };
    assert_eq!(field["source"], json!({"expr": "-float(total)"}));
    assert_eq!(field["reads"], json!([read("total")]));
    assert_eq!(
        field["when"],
        json!({"expr": r#"type == "refund""#, "reads": [read("type")]})
    );
}

#[test]
fn prints_the_same_output_for_yaml_and_json_configurations() {
    let yaml = check(&format!("{CONFIG_FIXTURES}/nginx_access.yaml"));
    let json = check(&format!("{CONFIG_FIXTURES}/nginx_access.json"));
    assert!(yaml.status.success() && json.status.success());
    assert_eq!(yaml.stdout, json.stdout);
}

#[test]
fn reports_warnings_with_their_position_and_succeeds() {
    let path = format!("{FIXTURES}/warnings.yaml");
    let output = check(&path);
    assert!(output.status.success());
    assert_eq!(
        stderr(&output),
        format!(
            "warning: {path}: schemas[0].fields[1]: field `total` has no source in any record at line 6, column 9\n\
             warning: {path}: parser.fields.note: no rule reads field `note` at line 12, column 11\n"
        )
    );
    assert_eq!(
        stdout_json(&output)["lineage"]["fields"][1]["source"],
        "same_name"
    );
}

#[test]
fn reports_every_diagnostic_and_fails_without_output_on_errors() {
    let path = format!("{FIXTURES}/errors.yaml");
    let output = check(&path);
    assert_eq!(output.status.code(), Some(1));
    assert!(output.stdout.is_empty());
    assert_eq!(
        stderr(&output),
        format!(
            "warning: {path}: parser.fields.note: no rule reads field `note` at line 12, column 11\n\
             error: {path}: mapper.rules[0].from: the parser outputs no field `amount` at line 17, column 29\n"
        )
    );
}

#[test]
fn fails_on_a_configuration_that_does_not_load() {
    let path = format!("{FIXTURES}/unknown_key.yaml");
    let output = check(&path);
    assert_eq!(output.status.code(), Some(1));
    assert!(output.stdout.is_empty());
    assert_eq!(
        stderr(&output),
        format!("error: {path}: unknown key `parsers` at line 2, column 1\n")
    );
}

#[test]
fn fails_on_a_missing_file() {
    let path = format!("{FIXTURES}/missing.yaml");
    let output = check(&path);
    assert_eq!(output.status.code(), Some(1));
    assert!(stderr(&output).starts_with(&format!("error: {path}: ")));
}

#[test]
fn exits_with_usage_error_on_unknown_arguments() {
    for args in [
        &[][..],
        &["check"],
        &["check", "a.yaml", "b.yaml"],
        &["run"],
        &["run", "a.yaml", "b.log", "c.log"],
        &["explain"],
        &["explain", "a.yaml", "b.log", "c.log"],
        &["convert", "a.yaml"],
        &["run", "--threads", "0", "a.yaml"],
        &["run", "--threads", "two", "a.yaml"],
        &["run", "a.yaml", "--threads"],
        &["check", "--threads", "2", "a.yaml"],
        &["run", "--records", "csv", "a.yaml"],
        &["run", "--records", "multiline", "a.yaml"],
        &["run", "--record-start", "^A", "a.yaml"],
        &["run", "--records", "json", "--record-start", "^A", "a.yaml"],
        &["run", "a.yaml", "--records"],
        &["check", "--records", "json", "a.yaml"],
        &["check", "--require-ok", "a.yaml"],
        &["check", "--report-unknown", "a.yaml"],
        &["check", "--report-fields", "a.yaml"],
        &["run", "a.yaml", "--reference-time"],
        &[
            "check",
            "--reference-time",
            "2026-01-01T00:00:00Z",
            "a.yaml",
        ],
    ] {
        let output = moldette(args);
        assert_eq!(output.status.code(), Some(2), "{args:?}");
        assert!(stderr(&output).starts_with("Usage: moldette"), "{args:?}");
    }
}

#[test]
fn names_an_option_it_does_not_expect() {
    for (args, option) in [
        (&["run", "--thread", "2", "a.yaml"][..], "--thread"),
        (&["explain", "a.yaml", "--strict"], "--strict"),
        (&["check", "--json", "a.yaml"], "--json"),
        (&["run", "--record=json", "a.yaml"], "--record=json"),
        (
            &["run", "--records", "json", "--records", "lines", "a.yaml"],
            "--records",
        ),
    ] {
        let output = moldette(args);
        assert_eq!(output.status.code(), Some(2), "{args:?}");
        assert_eq!(
            stderr(&output),
            format!("error: unexpected option `{option}`; `moldette --help` lists the options\n")
        );
    }
}

#[test]
fn prints_usage_and_version_on_request() {
    for args in [
        &["--help"][..],
        &["-h"],
        &["check", "--help"],
        &["run", "-h"],
        &["explain", "--help"],
        &["run", "a.yaml", "--threads", "2", "--help"],
    ] {
        let help = moldette(args);
        assert!(help.status.success(), "{args:?}");
        assert!(
            String::from_utf8_lossy(&help.stdout).starts_with("Usage: moldette"),
            "{args:?}"
        );
    }
    let version = moldette(&["--version"]);
    assert_eq!(
        String::from_utf8_lossy(&version.stdout),
        format!("moldette {}\n", env!("CARGO_PKG_VERSION"))
    );
}
