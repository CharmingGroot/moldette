//! How `moldette::framing` splits input into records. Each line gives the
//! framer (`lines`, `json` or `multiline` with the start `^S`, and an
//! optional record limit after `/`), the input bytes in hexadecimal and the
//! result of framing the input whole and in chunks of three bytes. A result
//! is `ok`, or the error kind (`invalid_utf8`, `too_long`, `unexpected` with
//! the byte in hexadecimal, `unterminated`) and record number, then the
//! records in hexadecimal separated by `,`. With a limit the two can differ,
//! as an unfinished record fails once it passes the limit.

use moldette::framing::{FrameErrorKind, Framer};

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
        for (name, limit) in [
            ("lines", None),
            ("json", None),
            ("multiline", None),
            ("lines", Some(4)),
            ("json", Some(6)),
            ("multiline", Some(6)),
        ] {
            let framer = match name {
                "lines" => Framer::lines(),
                "json" => Framer::json(),
                _ => Framer::multiline("^S").expect("valid pattern"),
            };
            let (framer, label) = match limit {
                Some(limit) => (framer.max_record_len(limit), format!("{name}/{limit}")),
                None => (framer, name.to_owned()),
            };
            println!(
                "{label}\t{}\t{}\t{}",
                hex(input),
                frame(framer.clone(), input, input.len()),
                frame(framer, input, 3)
            );
        }
    }
}

fn frame(mut framer: Framer, input: &[u8], chunk: usize) -> String {
    let mut records = Vec::new();
    let mut emit = |record: &str| records.push(hex(record.as_bytes()));
    let result = input
        .chunks(chunk.max(1))
        .try_for_each(|part| framer.push(part, &mut emit))
        .and_then(|()| framer.finish(&mut emit));
    let status = match result {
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
    format!("{status}\t{}", records.join(","))
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}
