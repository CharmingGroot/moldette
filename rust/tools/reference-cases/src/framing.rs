//! How `moldette::framing` splits input into records. Each line gives the
//! framer (`lines`, `json` or `multiline` with the start `^S`, an optional
//! record limit after `/`, and `+replace` for `InvalidBytes::Replace`), the
//! input bytes in hexadecimal and the result of framing the input whole and in
//! chunks of three bytes. A result is `ok`, or the error kind (`invalid_utf8`,
//! `too_long`, `unexpected` with the byte in hexadecimal, `unterminated`) and
//! record number, followed by `replaced` and the number of replacements when
//! there are any, then the records in hexadecimal separated by `,`. With a limit
//! the two can differ, as an unfinished record fails once it passes the limit.

use moldette::framing::{FrameErrorKind, Framer, InvalidBytes};

use crate::spec::Numbers;

const ALPHABET: &[&[u8]] = &[
    b"{",
    b"}",
    b"[",
    b"]",
    b"\"",
    b",",
    b":",
    b"\\",
    b" ",
    b"\n",
    b"\r",
    b"\t",
    b"\x0c",
    b"S",
    b"a",
    b"1",
    b"-",
    b"\xc3\xa9",
];

const FRAMERS: [(&str, Option<usize>); 6] = [
    ("lines", None),
    ("json", None),
    ("multiline", None),
    ("lines", Some(4)),
    ("json", Some(6)),
    ("multiline", Some(6)),
];

const INVALID: &[&[u8]] = &[
    b"\xef\xbb\xbf",
    b"\xff",
    b"\x80",
    b"\xc0\xaf",
    b"\xc3",
    b"\xe0\x80",
    b"\xe2\x82",
    b"\xed\xa0\x80",
    b"\xf0\x9f\x98",
    b"\xf4\x90\x80\x80",
    b"\xf0\x9f\x98\x80",
    b"\xe2\x82\xac",
];

pub(crate) fn write() {
    let mut random = Numbers(0x6672_616d);
    let mut inputs: Vec<Vec<u8>> = [
        &b""[..],
        b"a\nb\r\n\nc",
        b"S1\n 2\nS3\r\n\n",
        b"[1, {\"a\": [2]}, \"x\\\"]\" ]",
        b"{\"a\":1}{\"b\":2} 3 true",
        b"\xc3\xa9\n\xff\n",
        b"\xc3",
    ]
    .iter()
    .map(|input| input.to_vec())
    .collect();
    for _ in 0..1500 {
        let length = random.next().expect("number") % 40;
        let mut input = Vec::new();
        for _ in 0..length {
            let n = random.next().expect("number");
            match n % 60 {
                0 => input.push(0xff),
                1 => input.push(0xc3),
                _ => input.extend_from_slice(ALPHABET[(n / 60 % ALPHABET.len() as u64) as usize]),
            }
        }
        inputs.push(input);
    }
    for input in &inputs {
        for (name, limit) in FRAMERS {
            print_case(name, limit, InvalidBytes::Error, input);
        }
    }
    let mut decoded: Vec<Vec<u8>> = [
        &b"\xef\xbb\xbfa\nb"[..],
        b"\xef\xbb\xbf",
        b"\xef\xbb",
        b"a\n\xef\xbb\xbfb",
        b"\xff\xef\xbb\xbf1",
        b"\xe0\x80a\xf0\x9f\x98\xed\xa0\x80\n",
        b"[\"\xf4\x90\", \xc0]",
    ]
    .iter()
    .map(|input| input.to_vec())
    .collect();
    for _ in 0..500 {
        let length = random.next().expect("number") % 24;
        let mut input = Vec::new();
        for _ in 0..length {
            let n = random.next().expect("number");
            let symbols = if n.is_multiple_of(3) {
                INVALID
            } else {
                ALPHABET
            };
            input.extend_from_slice(symbols[(n / 3 % symbols.len() as u64) as usize]);
        }
        decoded.push(input);
    }
    for input in &decoded {
        for (name, limit) in FRAMERS {
            print_case(name, limit, InvalidBytes::Error, input);
        }
        for (name, limit) in [FRAMERS[0], FRAMERS[1], FRAMERS[2], FRAMERS[3]] {
            print_case(name, limit, InvalidBytes::Replace, input);
        }
    }
}

fn print_case(name: &str, limit: Option<usize>, invalid_bytes: InvalidBytes, input: &[u8]) {
    let framer = match name {
        "lines" => Framer::lines(),
        "json" => Framer::json(),
        _ => Framer::multiline("^S").expect("valid pattern"),
    }
    .invalid_bytes(invalid_bytes);
    let (framer, mut label) = match limit {
        Some(limit) => (framer.max_record_len(limit), format!("{name}/{limit}")),
        None => (framer, name.to_owned()),
    };
    if invalid_bytes == InvalidBytes::Replace {
        label.push_str("+replace");
    }
    println!(
        "{label}\t{}\t{}\t{}",
        hex(input),
        frame(framer.clone(), input, input.len()),
        frame(framer, input, 3)
    );
}

fn frame(mut framer: Framer, input: &[u8], chunk: usize) -> String {
    let mut records = Vec::new();
    let mut emit = |record: &str| records.push(hex(record.as_bytes()));
    let result = input
        .chunks(chunk.max(1))
        .try_for_each(|part| framer.push(part, &mut emit))
        .and_then(|()| framer.finish(&mut emit));
    let mut status = match result {
        Ok(()) => "ok".to_owned(),
        Err(err) => {
            let kind = match err.kind() {
                FrameErrorKind::InvalidUtf8 => "invalid_utf8".to_owned(),
                FrameErrorKind::TooLong(limit) => format!("too_long {limit}"),
                FrameErrorKind::UnexpectedJson(byte) => format!("unexpected {byte:02x}"),
                FrameErrorKind::UnterminatedJson => "unterminated".to_owned(),
                other => format!("{other:?}"),
            };
            format!("{kind}:{}", err.record())
        }
    };
    if framer.replacements() > 0 {
        status.push_str(&format!(" replaced {}", framer.replacements()));
    }
    format!("{status}\t{}", records.join(","))
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}
