//! The tables of the WHATWG Encoding Standard that `encoding_rs` decodes with,
//! for implementations that do not use `encoding_rs`:
//!
//! - `labels.tsv`: each label and the name of its encoding
//! - `single-byte.tsv`: for each single-byte encoding, the code point of each
//!   byte from 00 to FF in hexadecimal, or `-` for a byte it does not decode
//! - `jis0208.tsv`, `jis0212.tsv`, `euc-kr.tsv`, `big5.tsv`, `gb18030.tsv`:
//!   each pointer of the index of that name that decodes, and its code points
//!   in hexadecimal, separated by ` `
//! - `gb18030-ranges.tsv`: the first pointer of each run of four-byte gb18030
//!   pointers up to 39419 whose code points follow one another, and the code
//!   point of that pointer, or `-` for a run that does not decode
//! - `encoding_rs.version`: the version the tables were written from
//!
//! The labels are read from the `encoding_rs` source; the code points are the
//! results of decoding with it.

use std::fs;
use std::path::Path;

use encoding_rs::{BIG5, EUC_JP, EUC_KR, Encoding, GB18030, SHIFT_JIS};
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
    let two_byte =
        |encoding, leads: &[(u8, u8)], trails: &[(u8, u8)], pointer: &dyn Fn(u8, u8) -> usize| {
            let mut entries = Vec::new();
            for lead in leads.iter().flat_map(|&(low, high)| low..=high) {
                for trail in trails.iter().flat_map(|&(low, high)| low..=high) {
                    if let Some(points) = decode(encoding, &[lead, trail]) {
                        entries.push((pointer(lead, trail), points));
                    }
                }
            }
            index(entries)
        };
    let jis0208 = two_byte(
        SHIFT_JIS,
        &[(0x81, 0x9f), (0xe0, 0xfc)],
        &[(0x40, 0x7e), (0x80, 0xfc)],
        &|lead, trail| {
            let lead_offset = if lead < 0xa0 { 0x81 } else { 0xc1 };
            let offset = if trail < 0x7f { 0x40 } else { 0x41 };
            usize::from(lead - lead_offset) * 188 + usize::from(trail - offset)
        },
    );
    let euc_kr = two_byte(EUC_KR, &[(0x81, 0xfe)], &[(0x41, 0xfe)], &|lead, trail| {
        usize::from(lead - 0x81) * 190 + usize::from(trail - 0x41)
    });
    let big5 = two_byte(
        BIG5,
        &[(0x81, 0xfe)],
        &[(0x40, 0x7e), (0xa1, 0xfe)],
        &|lead, trail| {
            let offset = if trail < 0x7f { 0x40 } else { 0x62 };
            usize::from(lead - 0x81) * 157 + usize::from(trail - offset)
        },
    );
    let gb18030 = two_byte(
        GB18030,
        &[(0x81, 0xfe)],
        &[(0x40, 0x7e), (0x80, 0xfe)],
        &|lead, trail| {
            let offset = if trail < 0x7f { 0x40 } else { 0x41 };
            usize::from(lead - 0x81) * 190 + usize::from(trail - offset)
        },
    );
    let mut jis0212 = Vec::new();
    for lead in 0xa1..=0xfe {
        for trail in 0xa1..=0xfe {
            if let Some(points) = decode(EUC_JP, &[0x8f, lead, trail]) {
                jis0212.push((
                    usize::from(lead - 0xa1) * 94 + usize::from(trail - 0xa1),
                    points,
                ));
            }
        }
    }
    let mut ranges = String::new();
    let mut run: Option<(usize, Option<u32>)> = None;
    for pointer in 0..=39419usize {
        let bytes = [
            0x81 + (pointer / 12600) as u8,
            0x30 + (pointer / 1260 % 10) as u8,
            0x81 + (pointer / 10 % 126) as u8,
            0x30 + (pointer % 10) as u8,
        ];
        let point = decode(GB18030, &bytes).map(|points| points[0]);
        let follows = match run {
            Some((start, Some(first))) => point == Some(first + (pointer - start) as u32),
            Some((_, None)) => point.is_none(),
            None => false,
        };
        if !follows {
            run = Some((pointer, point));
            let point = point.map_or("-".to_owned(), |point| format!("{point:04x}"));
            ranges.push_str(&format!("{pointer}\t{point}\n"));
        }
    }
    for (name, table) in [
        ("jis0208", jis0208),
        ("jis0212", index(jis0212)),
        ("euc-kr", euc_kr),
        ("big5", big5),
        ("gb18030", gb18030),
    ] {
        fs::write(output.join(format!("{name}.tsv")), table).expect("index");
    }
    fs::write(output.join("gb18030-ranges.tsv"), ranges).expect("gb18030-ranges.tsv");
    fs::write(output.join("labels.tsv"), labels).expect("labels.tsv");
    fs::write(output.join("single-byte.tsv"), tables).expect("single-byte.tsv");
    fs::write(output.join("encoding_rs.version"), format!("{version}\n")).expect("version");
    fs::copy(source.join("LICENSE-WHATWG"), output.join("LICENSE-WHATWG")).expect("license");
}

/// The code points of `bytes` when they decode without an error.
fn decode(encoding: &'static Encoding, bytes: &[u8]) -> Option<Vec<u32>> {
    encoding
        .decode_without_bom_handling_and_without_replacement(bytes)
        .map(|text| text.chars().map(u32::from).collect())
}

fn index(mut entries: Vec<(usize, Vec<u32>)>) -> String {
    entries.sort_by_key(|(pointer, _)| *pointer);
    entries
        .iter()
        .map(|(pointer, points)| {
            let points: Vec<String> = points.iter().map(|point| format!("{point:04x}")).collect();
            format!("{pointer}\t{}\n", points.join(" "))
        })
        .collect()
}
