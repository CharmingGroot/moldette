use std::fs;
use std::path::PathBuf;
use std::process::Output;

use super::{FIXTURES, moldette, stderr};

fn test(examples: &str, options: &[&str]) -> Output {
    let config = format!("{FIXTURES}/classifiers.yaml");
    let mut args = vec!["test"];
    args.extend_from_slice(options);
    args.extend([config.as_str(), examples]);
    moldette(&args)
}

/// Writes `text` to a file of this test process and runs it.
fn test_text(name: &str, text: &str, options: &[&str]) -> (Output, String) {
    let path = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(name);
    fs::write(&path, text).expect("examples are written");
    let path = path.to_str().expect("UTF-8 path").to_owned();
    (test(&path, options), path)
}

fn stdout(output: &Output) -> String {
    String::from_utf8(output.stdout.clone()).expect("UTF-8 on stdout")
}

const MISSED: &str =
    "rule without an example: mapper.classifiers[0].rules[1], pattern `timed\\s+out`\n";

#[test]
fn passes_and_lists_the_rules_without_an_example() {
    let examples = format!("{FIXTURES}/classifiers_examples.yaml");
    let output = test(&examples, &[]);
    assert_eq!(
        stdout(&output),
        format!(
            "{MISSED}4 examples: 4 passed, 0 failed; 1 of 3 classifier rules without an example\n"
        )
    );
    assert_eq!(output.status.code(), Some(0));
    let required = test(&examples, &["--require-all-rules"]);
    assert_eq!(required.stdout, output.stdout);
    assert_eq!(required.status.code(), Some(3));
}

#[test]
fn prints_each_difference_and_the_rule_that_applied() {
    let (output, path) = test_text(
        "differences.yaml",
        r#"- name: timeout
  record: '{"message":"request timed out","tags":["a"]}'
  fields: {code: E-2, level: 4, ratio: 1, tags: [a, b]}
- record: '{"message":"sent"}'
  fields: {code: null}
- record: '{"message":"sent","ratio":"high"}'
  status: malformed
- record: '[]'
"#,
        &["--require-all-rules"],
    );
    assert_eq!(output.status.code(), Some(3));
    let printed = stdout(&output);
    let (failures, _) = printed.split_once("rule without").expect("missed rules");
    assert_eq!(
        failures,
        format!(
            r#"failed: {path}: `timeout` at line 1
  code: expected "E-2", got "E-1"
  level: expected 4, got 2
  ratio: expected 1, got no value
  tags: expected ["a","b"], got ["a"]
  applied: mapper.classifiers[0].rules[0], pattern `time.*out`
failed: {path}: example 2 at line 4
  code: expected no value, got "NONE"
  applied: no rule of mapper.classifiers[0]
failed: {path}: example 3 at line 6
  status: expected malformed, got {{"status":"ok","fields":{{"code":"NONE"}},"emptied":["ratio"],"emptied_by":{{"ratio":"type"}}}}
  applied: no rule of mapper.classifiers[0]
failed: {path}: example 4 at line 8
  status: expected ok, got {{"status":"malformed","reason":"expected a JSON object, found an array"}}
"#
        )
    );
    assert!(
        printed.ends_with(
            "4 examples: 0 passed, 4 failed; 2 of 3 classifier rules without an example\n"
        ),
        "{printed}"
    );
}

#[test]
fn reads_json_examples_and_a_reference_time() {
    let config = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../../examples/configs/syslog/config.yaml"
    );
    let path = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("syslog.json");
    let record = "<34>Nov 18 09:30:00 web-01 sshd[812]: session opened";
    let examples = serde_json::json!([
        {"record": record, "fields": {"time": "2026-11-18T09:30:00+09:00"}}
    ]);
    fs::write(&path, examples.to_string()).expect("examples are written");
    let path = path.to_str().expect("UTF-8 path");
    let time = ["--reference-time", "2026-11-20T00:00:00+09:00"];
    let output = moldette(&["test", time[0], time[1], config, path]);
    assert_eq!(
        stdout(&output),
        "1 examples: 1 passed, 0 failed\n",
        "{}",
        stderr(&output)
    );
    let without = moldette(&["test", config, path]);
    assert_eq!(without.status.code(), Some(3));
}

#[test]
fn rejects_a_field_that_the_output_schema_does_not_have() {
    let text = "- record: '{}'\n  fields: {cod: null}\n";
    let (output, path) = test_text("unknown_field.yaml", text, &[]);
    assert_eq!(output.status.code(), Some(1));
    assert_eq!(
        stderr(&output),
        format!("error: {path}: example 1 at line 1: the output schema has no field `cod`\n")
    );
}

/// The first code block of the kind `info` after `heading`.
fn documented(heading: &str, info: &str) -> &'static str {
    let document = include_str!("../../../../../docs/CONFIGURATION.md");
    let (_, section) = document.split_once(heading).expect("section");
    let (_, block) = section
        .split_once(&format!("\n```{info}\n"))
        .expect("code block");
    block.split_once("```").expect("end of the block").0
}

#[test]
fn documented_examples_pass_and_fail_as_shown() {
    let write = |name: &str, text: &str| {
        let path = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(name);
        fs::write(&path, text).expect("file is written");
        path.to_str().expect("UTF-8 path").to_owned()
    };
    let config = documented("\n### Classifiers\n", "yaml");
    let section = "\n## Example records\n";
    let examples = write("event-examples.yaml", documented(section, "yaml examples"));
    let passed = moldette(&["test", &write("event.yaml", config), &examples]);
    assert!(passed.status.success(), "{}", stdout(&passed));
    let changed = config.replace("disk.*full", "disk.*full|out");
    let failed = moldette(&["test", &write("event-changed.yaml", &changed), &examples]);
    assert_eq!(
        stdout(&failed).replace(&examples, "event-examples.yaml"),
        documented(section, "text")
    );
}

#[test]
fn takes_its_own_options_only() {
    let config = format!("{FIXTURES}/classifiers.yaml");
    let examples = format!("{FIXTURES}/classifiers_examples.yaml");
    for args in [
        ["test", "--require-ok", &config, &examples].as_slice(),
        &["test", &config],
        &["check", "--require-all-rules", &config],
        &["run", "--require-all-rules", &config, &examples],
    ] {
        assert_eq!(moldette(args).status.code(), Some(2), "{args:?}");
    }
}
