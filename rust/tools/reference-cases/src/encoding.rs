//! The tables of the WHATWG Encoding Standard that `encoding_rs` decodes with,
//! for implementations that do not use `encoding_rs`:
//!
//! - `labels.tsv`: each label and the name of its encoding
//! - `single-byte.tsv`: for each single-byte encoding, the code point of each
//!   byte from 00 to FF in hexadecimal, or `-` for a byte it does not decode
//! - `encoding_rs.version`: the version the tables were written from
//!
//! The labels are read from the `encoding_rs` source; the code points are the
//! results of decoding with it.

use std::fs;
use std::path::Path;

use encoding_rs::Encoding;
use regex::Regex;

pub(crate) fn write(source: &Path, output: &Path) {
    let version = source
        .file_name()
        .and_then(|name| name.to_str())
        .and_then(|name| name.strip_prefix("encoding_rs-"))
        .expect("the `encoding_rs-<version>` directory");
    let lib = fs::read_to_string(source.join("src/lib.rs")).expect("encoding_rs source");
    let array = Regex::new(r#"(?s)static LABELS_SORTED: \[&'static str; \d+\] = \[(.*?)\];"#)
        .expect("pattern")
        .captures(&lib)
        .expect("the labels of encoding_rs")[1]
        .to_owned();
    let mut labels = String::new();
    let mut single_byte: Vec<&'static Encoding> = Vec::new();
    for label in Regex::new(r#""([^"]*)""#)
        .expect("pattern")
        .captures_iter(&array)
    {
        let encoding = Encoding::for_label(label[1].as_bytes()).expect("a known label");
        labels.push_str(&format!("{}\t{}\n", &label[1], encoding.name()));
        if encoding.is_single_byte() && !single_byte.contains(&encoding) {
            single_byte.push(encoding);
        }
    }
    single_byte.sort_by_key(|encoding| encoding.name());
    let mut tables = String::new();
    for encoding in single_byte {
        let points: Vec<String> = (0..=255u8)
            .map(|byte| {
                match encoding.decode_without_bom_handling_and_without_replacement(&[byte]) {
                    Some(text) => {
                        format!("{:04x}", text.chars().next().expect("one character") as u32)
                    }
                    None => "-".to_owned(),
                }
            })
            .collect();
        tables.push_str(&format!("{}\t{}\n", encoding.name(), points.join(" ")));
    }
    fs::write(output.join("labels.tsv"), labels).expect("labels.tsv");
    fs::write(output.join("single-byte.tsv"), tables).expect("single-byte.tsv");
    fs::write(output.join("encoding_rs.version"), format!("{version}\n")).expect("version");
    fs::copy(source.join("LICENSE-WHATWG"), output.join("LICENSE-WHATWG")).expect("license");
}
