use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::process::{Command, Output, Stdio};
use std::thread;
use std::time::{Duration, Instant};

use super::{CONFIG_FIXTURES, DATA, FIXTURES, moldette, moldette_with_input, stderr};
use serde_json::{Value, json};

pub(crate) fn responses(output: &Output) -> Vec<Value> {
    String::from_utf8_lossy(&output.stdout)
        .lines()
        .map(|line| serde_json::from_str(line).expect("one JSON response per line"))
        .collect()
}

#[test]
fn prints_one_response_per_input_line_and_status_counts() {
    let config = format!("{CONFIG_FIXTURES}/order_api.yaml");
    let output = moldette(&["run", &config, &format!("{DATA}/order_api.ndjson")]);
    assert!(output.status.success());
    let responses = responses(&output);
    assert_eq!(responses.len(), 9);
    assert_eq!(
        responses[1],
        json!({
            "status": "ok",
            "fields": {
                "id": "A-1002",
                "status": "on hold",
                "customer": "C-101",
                "first_sku": "S-3",
                "first_quantity": 1,
                "total": 40.0,
                "paid": false,
                "created_at": "2026-11-18T18:45:10+09:00",
            },
            "emptied": [],
        })
    );
    assert_eq!(responses[3]["emptied"], json!(["first_quantity", "paid"]));
    assert_eq!(
        responses[4],
        json!({ "status": "missing_required", "fields": ["total"], "emptied": [], "record": 5 })
    );
    assert_eq!(responses[6]["status"], "malformed");
    assert!(responses[6]["reason"].is_string());
    assert_eq!(
        stderr(&output),
        "9 records: 4 ok, 3 malformed, 2 missing_required, 0 emptied\n"
    );
}

#[test]
fn reads_standard_input_without_an_input_file() {
    let config = format!("{CONFIG_FIXTURES}/nginx_access.yaml");
    let log = format!("{DATA}/nginx_access.log");
    let from_file = moldette(&["run", &config, &log]);
    let from_stdin = moldette_with_input(&["run", &config], &fs::read(&log).expect("access log"));
    assert!(from_file.status.success() && from_stdin.status.success());
    assert_eq!(from_stdin.stdout, from_file.stdout);
    assert_eq!(responses(&from_stdin).len(), 9);
}

#[test]
fn processes_a_csv_header_row_as_a_record() {
    let config = format!("{CONFIG_FIXTURES}/order_export.yaml");
    let csv = fs::read_to_string(format!("{DATA}/order_export.csv")).expect("order export");
    let with_header = moldette_with_input(&["run", &config], csv.as_bytes());
    let rows = csv.split_once('\n').expect("header row").1;
    let without_header = moldette_with_input(&["run", &config], rows.as_bytes());
    let (with_header, mut without_header) = (responses(&with_header), responses(&without_header));
    assert_eq!(with_header.len(), without_header.len() + 1);
    for response in &mut without_header {
        if let Some(record) = response.get_mut("record") {
            *record = json!(record.as_u64().expect("record number") + 1);
        }
    }
    assert_eq!(with_header[1..], without_header[..]);
}

#[test]
fn fails_when_the_configuration_has_no_pipeline_sections() {
    let config = format!("{FIXTURES}/parser_only.yaml");
    let output = moldette(&["run", &config]);
    assert_eq!(output.status.code(), Some(1));
    assert!(output.stdout.is_empty());
    assert_eq!(
        stderr(&output),
        format!("error: {config}: configuration has no mapper, resp section\n")
    );
}

#[test]
fn fails_on_a_configuration_error_before_reading_input() {
    let config = format!("{FIXTURES}/errors.yaml");
    let input = "{\"id\":\"A-1\"}\n".repeat(100_000);
    let output = moldette_with_input(&["run", &config], input.as_bytes());
    assert_eq!(output.status.code(), Some(1));
    assert!(output.stdout.is_empty());
    assert!(stderr(&output).contains("error: "));
}

#[test]
fn stops_at_a_line_that_is_not_utf8() {
    let config = format!("{CONFIG_FIXTURES}/order_api.yaml");
    let output = moldette_with_input(
        &["run", &config],
        b"{\"id\":\"A-1\"}\n\xff\n{\"id\":\"A-3\"}\n",
    );
    assert_eq!(output.status.code(), Some(1));
    assert_eq!(responses(&output).len(), 1);
    assert!(stderr(&output).starts_with("error: standard input: record 2: "));
}

#[test]
fn fails_on_a_missing_input_file() {
    let config = format!("{CONFIG_FIXTURES}/order_api.yaml");
    let input = format!("{DATA}/missing.ndjson");
    let output = moldette(&["run", &config, &input]);
    assert_eq!(output.status.code(), Some(1));
    assert!(stderr(&output).starts_with(&format!("error: {input}: ")));
}

#[test]
fn stops_reading_once_standard_output_closes() {
    let config = format!("{CONFIG_FIXTURES}/order_api.yaml");
    let mut child = Command::new(env!("CARGO_BIN_EXE_moldette"))
        .args(["run", "--threads", "2", &config])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .expect("moldette starts");
    let mut stdin = child.stdin.take().expect("piped standard input");
    let writer = thread::spawn(move || {
        let line = b"{\"id\":\"A-1\"}\n".repeat(1024);
        while stdin.write_all(&line).is_ok() {}
    });
    let mut first = String::new();
    BufReader::new(child.stdout.take().expect("piped standard output"))
        .read_line(&mut first)
        .expect("first response");
    assert!(first.starts_with("{\"status\""));
    let deadline = Instant::now() + Duration::from_secs(20);
    let status = loop {
        if let Some(status) = child.try_wait().expect("moldette status") {
            break status;
        }
        if Instant::now() > deadline {
            child.kill().expect("moldette stops");
            panic!("moldette kept reading after standard output closed");
        }
        thread::sleep(Duration::from_millis(20));
    };
    assert!(status.success());
    writer.join().expect("input writer finishes");
}

#[test]
fn reference_time_gives_the_year_of_timestamps_without_one() {
    let config = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../../examples/configs/syslog/config.yaml"
    );
    let input = b"<30>Dec 31 23:59:50 web-1 orders[4721]: order A-1 saved\n\
                  <30>Jan  1 00:00:20 web-1 orders[4721]: order A-2 saved\n";
    let time = |output: &Output| -> Vec<Value> {
        responses(output)
            .iter()
            .map(|response| response["fields"]["time"].clone())
            .collect()
    };

    let output = moldette_with_input(
        &[
            "run",
            "--reference-time",
            "2027-01-01T00:00:30+09:00",
            config,
        ],
        input,
    );
    assert!(output.status.success());
    assert_eq!(
        time(&output),
        [
            json!("2026-12-31T23:59:50+09:00"),
            json!("2027-01-01T00:00:20+09:00")
        ]
    );

    let without = moldette_with_input(&["run", config], input);
    let missing = |record: u32| {
        json!({
            "status": "missing_required",
            "fields": ["time"],
            "emptied": ["time"],
            "emptied_by": {"time": "timestamp"},
            "record": record,
        })
    };
    assert_eq!(responses(&without), [missing(1), missing(2)]);

    let invalid = moldette(&["run", "--reference-time", "2027-01-01", config]);
    assert_eq!(invalid.status.code(), Some(2));
    assert_eq!(
        stderr(&invalid),
        "error: --reference-time: `2027-01-01` is not an RFC 3339 time\n"
    );
}

#[test]
fn require_ok_exits_with_its_own_status_and_keeps_the_output() {
    let strict = "../../../specification/conformance/resp/config.yaml";
    let cases = [
        (strict, r#"{"id":"A-1","total":1}"#, 0),
        (strict, "", 0),
        (strict, r#"{"total":1}"#, 3),
        (strict, r#"{"id":"A-1","total":"n/a"}"#, 3),
        (strict, "not json", 3),
    ];
    for (config, input, code) in cases {
        for command in ["run", "explain"] {
            let required =
                moldette_with_input(&[command, "--require-ok", config], input.as_bytes());
            let plain = moldette_with_input(&[command, config], input.as_bytes());
            assert_eq!(required.status.code(), Some(code), "{command} {input}");
            assert_eq!(plain.status.code(), Some(0), "{command} {input}");
            assert_eq!(required.stdout, plain.stdout, "{command} {input}");
            assert_eq!(required.stderr, plain.stderr, "{command} {input}");
        }
    }
}

#[test]
fn require_ok_reports_input_and_configuration_errors_as_before() {
    let config = format!("{CONFIG_FIXTURES}/order_api.yaml");
    let invalid = moldette_with_input(&["run", "--require-ok", &config], b"not json\n\xff\n");
    assert_eq!(invalid.status.code(), Some(1));
    let missing = moldette(&["run", "--require-ok", "missing.yaml"]);
    assert_eq!(missing.status.code(), Some(1));
}

#[test]
fn report_unknown_lists_fields_after_the_counts_and_keeps_the_output() {
    let config = format!("{FIXTURES}/ignored.yaml");
    let mut input = String::new();
    for i in 1..=700 {
        input.push_str(if i % 2 == 0 {
            "bad\n"
        } else {
            "{\"id\":\"A\",\"meta\":1,\"note\":2}\n"
        });
    }
    input.push_str("{\"id\":\"B\",\"coupon\":\"x\"}\n");
    for threads in ["1", "4"] {
        let args = ["run", "--threads", threads, &config];
        let plain = moldette_with_input(&args, input.as_bytes());
        let args = ["run", "--report-unknown", "--threads", threads, &config];
        let output = moldette_with_input(&args, input.as_bytes());
        assert!(output.status.success());
        assert_eq!(output.stdout, plain.stdout);
        assert_eq!(
            stderr(&output),
            stderr(&plain)
                + "unknown field: /note in 350 records, first in record 1\n\
                   unknown field: /coupon in 1 record, first in record 701\n"
        );
    }
}

#[test]
fn report_fields_shows_where_an_optional_field_stopped() {
    let config = format!("{FIXTURES}/renamed.yaml");
    let mut input = String::new();
    for i in 1..=1000 {
        input.push_str(match i {
            10 => "src=10.0.0.1 bytes=5\n",
            20 => "action=accept src=10.0.0.1 bytes=n/a\n",
            1..=600 => "action=accept src=10.0.0.1 bytes=5\n",
            _ => "action=accept srcip=10.0.0.1 bytes=5\n",
        });
    }
    for command in ["run", "explain"] {
        for threads in ["1", "4"] {
            let args = [command, "--threads", threads, &config];
            let plain = moldette_with_input(&args, input.as_bytes());
            let args = [
                command,
                "--report-fields",
                "--report-unknown",
                "--threads",
                threads,
                &config,
            ];
            let output = moldette_with_input(&args, input.as_bytes());
            assert!(output.status.success());
            assert_eq!(output.stdout, plain.stdout);
            assert_eq!(
                stderr(&output),
                stderr(&plain)
                    + "field: action in 999 of 999 ok records\n\
                       field: source_ip in 599 of 999 ok records, last in record 600\n\
                       field: bytes in 998 of 999 ok records, last in record 1000, emptied in 1\n\
                       field: region in 0 of 999 ok records\n\
                       unknown field: srcip in 400 records, first in record 601\n"
            );
        }
    }
}
