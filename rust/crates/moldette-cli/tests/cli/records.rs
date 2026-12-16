use std::env;
use std::fs;
use std::io::Write;
use std::path::PathBuf;
use std::process;

use flate2::Compression;
use flate2::write::GzEncoder;

use super::run::responses;
use super::{CONFIG_FIXTURES, DATA, FIXTURES, moldette, moldette_with_input, stderr};

const CONFORMANCE: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../../specification/conformance"
);

fn config() -> String {
    format!("{CONFIG_FIXTURES}/order_api.yaml")
}

fn orders() -> Vec<String> {
    fs::read_to_string(format!("{DATA}/order_api.ndjson"))
        .expect("order API data")
        .lines()
        .take(6)
        .map(str::to_owned)
        .collect()
}

fn ndjson() -> String {
    orders().iter().map(|order| format!("{order}\n")).collect()
}

fn gzip(text: &[u8]) -> Vec<u8> {
    let mut encoder = GzEncoder::new(Vec::new(), Compression::default());
    encoder.write_all(text).expect("compressed in memory");
    encoder.finish().expect("compressed in memory")
}

struct TempFile(PathBuf);

impl TempFile {
    fn new(name: &str, contents: &[u8]) -> Self {
        let path = env::temp_dir().join(format!("moldette-cli-{}-{name}", process::id()));
        fs::write(&path, contents).expect("temporary file is written");
        Self(path)
    }

    fn path(&self) -> &str {
        self.0.to_str().expect("UTF-8 temporary path")
    }
}

impl Drop for TempFile {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

#[test]
fn a_json_array_and_concatenated_values_read_like_one_record_per_line() {
    let expected = moldette_with_input(&["run", &config()], ndjson().as_bytes());
    let pretty: Vec<String> = orders()
        .iter()
        .map(|order| order.replace(",\"", ",\n    \""))
        .collect();
    let array = format!("[\n  {}\n]\n", pretty.join(",\n  "));
    let concatenated = orders().concat();
    for input in [array, concatenated] {
        let output =
            moldette_with_input(&["run", "--records", "json", &config()], input.as_bytes());
        assert!(output.status.success(), "{}", stderr(&output));
        assert_eq!(output.stdout, expected.stdout);
        assert_eq!(stderr(&output), stderr(&expected));
    }
}

#[test]
fn multiline_records_join_the_lines_that_do_not_start_one() {
    let expected = moldette_with_input(&["run", &config()], ndjson().as_bytes());
    let input: String = orders()
        .iter()
        .map(|order| format!("{}\n", order.replace(",\"", ",\n  \"")))
        .collect();
    for command in ["run", "explain"] {
        let expected = moldette_with_input(&[command, &config()], ndjson().as_bytes());
        let output = moldette_with_input(
            &[
                command,
                "--records",
                "multiline",
                "--record-start",
                "^\\{",
                &config(),
            ],
            input.as_bytes(),
        );
        assert!(output.status.success(), "{}", stderr(&output));
        assert_eq!(output.stdout, expected.stdout, "{command}");
    }
    let lines = moldette_with_input(&["run", &config()], input.as_bytes());
    assert_ne!(lines.stdout, expected.stdout);
}

#[test]
fn json_input_that_ends_inside_a_value_fails_after_the_records_before_it() {
    let input = format!("[{},{}", orders()[0], &orders()[1][..20]);
    let output = moldette_with_input(&["run", "--records", "json", &config()], input.as_bytes());
    assert_eq!(output.status.code(), Some(1));
    assert_eq!(responses(&output).len(), 1);
    assert_eq!(
        stderr(&output),
        "error: standard input: record 2: the input ends inside a JSON value\n"
    );
}

#[test]
fn gzip_input_files_are_decompressed_member_after_member() {
    let expected = moldette_with_input(&["run", &config()], ndjson().as_bytes());
    let orders = orders();
    let (first, second) = orders.split_at(2);
    let mut compressed = gzip(format!("{}\n", first.join("\n")).as_bytes());
    compressed.extend(gzip(format!("{}\n", second.join("\n")).as_bytes()));
    let file = TempFile::new("orders.ndjson.gz", &compressed);
    let output = moldette(&["run", &config(), file.path()]);
    assert!(output.status.success(), "{}", stderr(&output));
    assert_eq!(output.stdout, expected.stdout);
}

#[test]
fn a_damaged_gzip_file_fails_at_the_record_it_could_not_read() {
    let compressed = gzip(ndjson().repeat(50).as_bytes());
    let file = TempFile::new("damaged.ndjson.gz", &compressed[..compressed.len() * 2 / 3]);
    let output = moldette(&["run", &config(), file.path()]);
    assert_eq!(output.status.code(), Some(1));
    let read = responses(&output).len();
    assert!(read > 0);
    assert!(
        stderr(&output).starts_with(&format!("error: {}: record {}: ", file.path(), read + 1)),
        "{}",
        stderr(&output)
    );
}

#[test]
fn only_files_ending_in_gz_are_decompressed() {
    let file = TempFile::new("orders.ndjson", &gzip(ndjson().as_bytes()));
    let output = moldette(&["run", &config(), file.path()]);
    assert_eq!(output.status.code(), Some(1));
    assert!(output.stdout.is_empty());
    assert!(stderr(&output).starts_with(&format!(
        "error: {}: record 1: not valid UTF-8",
        file.path()
    )));
}

#[test]
fn rejects_an_invalid_record_start_pattern() {
    let output = moldette(&[
        "run",
        "--records",
        "multiline",
        "--record-start",
        "(",
        "a.yaml",
    ]);
    assert_eq!(output.status.code(), Some(2));
    assert_eq!(
        stderr(&output),
        "error: --record-start: argument `record_start` has pattern `(`: syntax error\n"
    );
}

/// The orders with the city of the first written as `city`.
fn orders_in(city: &[u8]) -> Vec<u8> {
    let text = ndjson();
    let (before, after) = text.split_once("Springfield").expect("a city to replace");
    [before.as_bytes(), city, after.as_bytes()].concat()
}

#[test]
fn input_in_another_encoding_reads_like_the_same_text_in_utf8() {
    let expected = moldette_with_input(&["run", &config()], &orders_in("똠방".as_bytes()));
    let euc_kr = orders_in(b"\x8c\x63\xb9\xe6");
    let mut utf16 = vec![0xff, 0xfe];
    for unit in String::from_utf8(orders_in("똠방".as_bytes()))
        .expect("UTF-8 orders")
        .encode_utf16()
    {
        utf16.extend(unit.to_le_bytes());
    }
    for (label, input) in [("euc-kr", euc_kr), (" UTF-16LE ", utf16)] {
        let output = moldette_with_input(&["run", "--encoding", label, &config()], &input);
        assert!(output.status.success(), "{label}: {}", stderr(&output));
        assert_eq!(output.stdout, expected.stdout, "{label}");
        assert_eq!(stderr(&output), stderr(&expected), "{label}");
    }
}

#[test]
fn replaced_sequences_are_counted_after_the_statuses() {
    let expected = moldette_with_input(
        &["run", &config()],
        &orders_in("Spring\u{FFFD}field".as_bytes()),
    );
    let output = moldette_with_input(
        &["run", "--invalid-bytes", "replace", &config()],
        &orders_in(b"Spring\xfffield"),
    );
    assert!(output.status.success(), "{}", stderr(&output));
    assert_eq!(output.stdout, expected.stdout);
    assert_eq!(
        stderr(&output),
        stderr(&expected).replace('\n', "; 1 invalid byte sequences replaced\n")
    );
    let output = moldette_with_input(
        &["run", "--invalid-bytes=replace", &config()],
        ndjson().as_bytes(),
    );
    assert!(stderr(&output).ends_with("; 0 invalid byte sequences replaced\n"));
}

#[test]
fn an_invalid_sequence_in_another_encoding_fails_at_its_record() {
    let mut input = ndjson().into_bytes();
    input.extend(b"{\"id\":\"\x80\"}\n");
    let output = moldette_with_input(&["run", "--encoding", "euc-kr", &config()], &input);
    assert_eq!(output.status.code(), Some(1));
    assert_eq!(responses(&output).len(), 6);
    assert_eq!(
        stderr(&output),
        "error: standard input: record 7: not valid EUC-KR\n"
    );
}

#[test]
fn rejects_an_unknown_encoding_and_invalid_bytes_choice() {
    let output = moldette(&["run", "--encoding", "replacement", "a.yaml"]);
    assert_eq!(output.status.code(), Some(2));
    assert_eq!(
        stderr(&output),
        "error: --encoding: `replacement` is not a supported encoding label\n"
    );
    let output = moldette(&["run", "--invalid-bytes", "skip", "a.yaml"]);
    assert_eq!(output.status.code(), Some(2));
    assert!(stderr(&output).starts_with("Usage:"));
}

#[test]
fn hints_at_json_records_when_a_json_input_starts_with_an_array() {
    let json = format!("{FIXTURES}/ignored.yaml");
    let kv = format!("{FIXTURES}/kv.yaml");
    let hint = "hint: the first line starts a JSON array; \
                `--records json` reads its elements as records\n";
    for (args, input, hinted) in [
        (&["run", &json][..], "[\n{\"id\":\"A\"}\n]\n", true),
        (&["explain", &json], " [1]\n", true),
        (&["run", "--records", "lines", &json], "[]\n", true),
        (
            &["run", "--records", "json", &json],
            "[{\"id\":\"A\"}]\n",
            false,
        ),
        (&["run", &json], "{\"id\":\"A\"}\n[]\n", false),
        (&["run", &json], "", false),
        (&["run", &kv], "[id=A\n", false),
    ] {
        let output = moldette_with_input(args, input.as_bytes());
        assert!(output.status.success(), "{args:?}");
        assert_eq!(stderr(&output).ends_with(hint), hinted, "{args:?} {input}");
    }
}

#[test]
fn a_header_is_checked_before_any_record_and_gives_no_response() {
    let config = format!("{CONFORMANCE}/delimited-header/config.yaml");
    let header = "item;\"net; total\";note";
    let run = |input: &str| moldette_with_input(&["run", &config], input.as_bytes());

    let fits = run(&format!("{header}\nS-1;2;x\nS-2;many;x\n"));
    assert!(fits.status.success());
    assert_eq!(
        String::from_utf8_lossy(&fits.stdout),
        "{\"status\":\"ok\",\"fields\":{\"id\":\"S-1\",\"total\":2.0},\"emptied\":[]}\n\
         {\"status\":\"missing_required\",\"fields\":[\"total\"],\"emptied\":[\"total\"],\"record\":3}\n"
    );

    let added = run(&format!("{header};tax\nS-1;2;x;1\n"));
    assert!(added.status.success());
    assert!(
        stderr(&added).starts_with(
            "warning: standard input: header column `tax` is not in `parser.columns`\n"
        )
    );

    let rows = "S-1;x;2\n".repeat(5000);
    let moved = run(&format!("item;note;\"net; total\"\n{rows}"));
    assert_eq!(moved.status.code(), Some(1));
    assert!(moved.stdout.is_empty());
    assert_eq!(
        stderr(&moved),
        "error: standard input: record 1: header column 1 is `note`, not `net; total`\n"
    );

    assert!(run("").status.success());
}
