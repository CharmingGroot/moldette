//! Runs the cases of `specification/conformance/`, which every implementation of moldette
//! runs; the format is described in `specification/conformance/README.md`.

use std::fs;
use std::path::{Path, PathBuf};

use moldette::config::{Config, Registry};
use moldette::framing::{FramerBuilder, InvalidBytes};
use moldette::{Context, Pipeline};
use moldette_spec::json::JsonResponse;
use serde_json::{Map, Value};

const CASES: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../../specification/conformance"
);
const OPTIONS: [&str; 5] = [
    "records",
    "record_start",
    "invalid_bytes",
    "encoding",
    "reference_time",
];

#[test]
fn every_case_responds_as_expected() {
    let mut cases: Vec<PathBuf> = fs::read_dir(CASES)
        .expect("conformance directory")
        .map(|entry| entry.expect("directory entry").path())
        .filter(|path| path.is_dir())
        .collect();
    cases.sort();
    assert!(!cases.is_empty(), "no case was found");
    for case in &cases {
        run_case(case);
    }
}

fn run_case(case: &Path) {
    let name = case.file_name().expect("case name").to_string_lossy();
    let options = options(case, &name);
    let pipeline = pipeline(case, &name);
    let context = match options.get("reference_time") {
        Some(time) => {
            let text = time.as_str().expect("reference_time is a string");
            let time = moldette_spec::rfc3339::parse(text)
                .unwrap_or_else(|| panic!("{name}: reference_time `{text}` is not RFC 3339"));
            Context::with_reference(time)
        }
        None => Context::default(),
    };
    let input = fs::read(file(case, "input", &name)).expect("input");
    let records = records(&options, &input, &name);
    let header = usize::from(pipeline.has_header());
    for record in records.iter().take(header) {
        pipeline
            .check_header(record)
            .unwrap_or_else(|err| panic!("{name}: {err}"));
    }
    let actual: Vec<String> = records
        .iter()
        .zip(1..)
        .skip(header)
        .map(|(raw, record)| {
            let response = pipeline.process_with(raw, &context);
            serde_json::to_string(&JsonResponse::new(&response).record(record))
                .expect("response JSON")
        })
        .collect();
    let expected = fs::read_to_string(case.join("expected.ndjson")).expect("expected.ndjson");
    let expected: Vec<&str> = expected.lines().collect();
    for (index, (actual, expected)) in actual.iter().zip(&expected).enumerate() {
        let record = index + 1;
        // The reason of a malformed record is not compared; see #158.
        if is_malformed(expected) {
            assert!(is_malformed(actual), "{name}: record {record}: {actual}");
        } else {
            assert_eq!(actual, expected, "{name}: record {record}");
        }
    }
    assert_eq!(actual.len(), expected.len(), "{name}: number of responses");
}

fn options(case: &Path, name: &str) -> Map<String, Value> {
    let Ok(text) = fs::read_to_string(case.join("case.json")) else {
        return Map::new();
    };
    let options: Map<String, Value> =
        serde_json::from_str(&text).unwrap_or_else(|err| panic!("{name}: case.json: {err}"));
    for key in options.keys() {
        assert!(
            OPTIONS.contains(&key.as_str()),
            "{name}: unknown case.json key `{key}`"
        );
    }
    options
}

fn pipeline(case: &Path, name: &str) -> Pipeline {
    let path = file(case, "config", name);
    let text = fs::read_to_string(&path).expect("configuration");
    let config = if path
        .extension()
        .is_some_and(|extension| extension == "json")
    {
        Config::from_json(&text)
    } else {
        Config::from_yaml(&text)
    }
    .unwrap_or_else(|err| panic!("{name}: {err}"));
    let report = config.check();
    assert!(!report.has_errors(), "{name}: the configuration has errors");
    let specs = config
        .build(&Registry::new())
        .unwrap_or_else(|err| panic!("{name}: {err}"));
    Pipeline::from_specs(&specs).unwrap_or_else(|err| panic!("{name}: {err}"))
}

fn records(options: &Map<String, Value>, input: &[u8], name: &str) -> Vec<String> {
    let option = |key: &str| {
        options
            .get(key)
            .map(|value| value.as_str().expect("string option"))
    };
    let mut framer = match option("records").unwrap_or("lines") {
        "lines" => FramerBuilder::lines(),
        "json" => FramerBuilder::json(),
        "multiline" => {
            let start = option("record_start").expect("record_start for multiline records");
            FramerBuilder::multiline(start).unwrap_or_else(|err| panic!("{name}: {err}"))
        }
        other => panic!("{name}: unknown records `{other}`"),
    }
    .invalid_bytes(match option("invalid_bytes").unwrap_or("error") {
        "error" => InvalidBytes::Error,
        "replace" => InvalidBytes::Replace,
        other => panic!("{name}: unknown invalid_bytes `{other}`"),
    });
    if let Some(label) = option("encoding") {
        framer = framer
            .encoding(label)
            .unwrap_or_else(|err| panic!("{name}: {err}"));
    }
    let mut framer = framer.build();
    let mut records = Vec::new();
    let mut emit = |record: &str| records.push(record.to_owned());
    framer
        .push(input, &mut emit)
        .and_then(|()| framer.finish(&mut emit))
        .unwrap_or_else(|err| panic!("{name}: record {}: {}", err.record(), err.kind()));
    records
}

/// Returns the one file of a case whose name without extension is `stem`.
fn file(case: &Path, stem: &str, name: &str) -> PathBuf {
    let found: Vec<PathBuf> = fs::read_dir(case)
        .expect("case directory")
        .map(|entry| entry.expect("directory entry").path())
        .filter(|path| path.file_stem().is_some_and(|found| found == stem))
        .collect();
    match <[PathBuf; 1]>::try_from(found) {
        Ok([path]) => path,
        Err(found) => panic!("{name}: {} `{stem}` files instead of one", found.len()),
    }
}

fn is_malformed(response: &str) -> bool {
    let value: Value = serde_json::from_str(response).expect("response JSON");
    value.get("status").and_then(Value::as_str) == Some("malformed")
}
