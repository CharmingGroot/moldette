//! How `moldette::framing` splits input into records. Each line gives the
//! framer (`lines`, `json` or `multiline` with the start `^S`, an optional
//! record limit after `/`, `+replace` for `InvalidBytes::Replace`, and the
//! label of an encoding after `@`), the
//! input bytes in hexadecimal and the result of framing the input whole and in
//! chunks of three bytes. A result is `ok`, or the error kind (`invalid_utf8`,
//! `too_long`, `unexpected` with the byte in hexadecimal, `unterminated`) and
//! record number, followed by `replaced` and the number of replacements when
//! there are any, then the records in hexadecimal separated by `,`. With a limit
//! the two can differ, as an unfinished record fails once it passes the limit.

use moldette::framing::{FrameErrorKind, Framer, FramerBuilder, InvalidBytes};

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
        b"\nabcd\r\nb",
        b"a\nS12345\r\n",
        b"abcd\r",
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
            print_case(name, limit, InvalidBytes::Error, None, input);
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
        print_cases(input, None);
    }
    let all_bytes: Vec<u8> = (0..=255).collect();
    let labels =
        std::fs::read_to_string("../specification/reference-cases/encoding/single-byte.tsv")
            .expect("single-byte.tsv");
    for name in labels.lines().filter_map(|line| line.split('\t').next()) {
        let label = name.to_ascii_lowercase();
        print_case("lines", None, InvalidBytes::Error, Some(&label), &all_bytes);
        print_case(
            "lines",
            None,
            InvalidBytes::Replace,
            Some(&label),
            &all_bytes,
        );
    }
    for label in ["windows-1253", "iso-8859-8", "koi8-u", "x-user-defined"] {
        for _ in 0..60 {
            let length = random.next().expect("number") % 24;
            let mut input = Vec::new();
            for _ in 0..length {
                let n = random.next().expect("number");
                if n.is_multiple_of(2) {
                    input.push((n / 2 % 256) as u8);
                } else {
                    input.extend_from_slice(ALPHABET[(n / 2 % ALPHABET.len() as u64) as usize]);
                }
            }
            print_cases(&input, Some(label));
        }
    }
    const UNITS: [u16; 12] = [
        0x000a, 0x0053, 0x0061, 0x007b, 0x0022, 0x00e9, 0xac00, 0xd83d, 0xde00, 0xd800, 0xfeff,
        0xfffe,
    ];
    for (label, big_endian) in [("utf-16le", false), ("utf-16be", true)] {
        for _ in 0..150 {
            let length = random.next().expect("number") % 16;
            let mut input = Vec::new();
            for _ in 0..length {
                let n = random.next().expect("number");
                if n.is_multiple_of(20) {
                    input.push(0x0a);
                    continue;
                }
                let unit = UNITS[(n / 20 % UNITS.len() as u64) as usize];
                let bytes = if big_endian {
                    unit.to_be_bytes()
                } else {
                    unit.to_le_bytes()
                };
                input.extend_from_slice(&bytes);
            }
            print_cases(&input, Some(label));
        }
    }
    for label in [
        "gbk",
        "gb18030",
        "big5",
        "euc-jp",
        "iso-2022-jp",
        "shift_jis",
        "euc-kr",
    ] {
        for _ in 0..80 {
            let length = random.next().expect("number") % 10;
            let mut input = Vec::new();
            for _ in 0..length {
                let n = random.next().expect("number");
                multi_byte_unit(label, n, &mut input);
            }
            print_cases(&input, Some(label));
        }
    }
}

/// Appends a byte sequence for `label` chosen by `n`: a sequence that may
/// decode, an ASCII symbol, or a sequence that is cut or invalid.
fn multi_byte_unit(label: &str, n: u64, input: &mut Vec<u8>) {
    let byte =
        |shift: u32, low: u8, high: u8| low + ((n >> shift) % (u64::from(high - low) + 1)) as u8;
    match (n % 8, label) {
        (0 | 1, _) => {
            input.extend_from_slice(ALPHABET[((n >> 3) % ALPHABET.len() as u64) as usize])
        }
        (2, _) => input.push(byte(3, 0x80, 0xff)),
        (3, "iso-2022-jp") => {
            const ESCAPES: [&[u8]; 7] = [
                b"\x1b$B", b"\x1b$@", b"\x1b(B", b"\x1b(J", b"\x1b(I", b"\x1b(X", b"\x1b",
            ];
            input.extend_from_slice(ESCAPES[((n >> 3) % ESCAPES.len() as u64) as usize]);
        }
        (3, "gbk" | "gb18030") => input.extend_from_slice(&[
            byte(3, 0x81, 0xfe),
            byte(11, 0x30, 0x39),
            byte(19, 0x81, 0xfe),
            byte(27, 0x30, 0x39),
        ]),
        (4, "gbk" | "gb18030") => input.extend_from_slice(&[
            byte(3, 0x90, 0xe3),
            byte(11, 0x30, 0x39),
            byte(19, 0x81, 0xfe),
            byte(27, 0x30, 0x39),
        ]),
        (3 | 4, "euc-jp") => {
            input.extend_from_slice(&[0x8f, byte(3, 0xa1, 0xfe), byte(11, 0xa1, 0xfe)])
        }
        (5, "euc-jp") => input.extend_from_slice(&[0x8e, byte(3, 0xa0, 0xe0)]),
        (_, "iso-2022-jp") => input.extend_from_slice(&[byte(3, 0x21, 0x7e), byte(11, 0x21, 0x7e)]),
        (_, "shift_jis") => input.extend_from_slice(&[byte(3, 0x81, 0xfc), byte(11, 0x40, 0xfc)]),
        (_, "euc-jp") => input.extend_from_slice(&[byte(3, 0xa1, 0xfe), byte(11, 0xa1, 0xfe)]),
        (_, "big5") => input.extend_from_slice(&[byte(3, 0x81, 0xfe), byte(11, 0x40, 0xfe)]),
        _ => input.extend_from_slice(&[byte(3, 0x81, 0xfe), byte(11, 0x40, 0xfe)]),
    }
}

fn print_cases(input: &[u8], encoding: Option<&str>) {
    for (name, limit) in FRAMERS {
        print_case(name, limit, InvalidBytes::Error, encoding, input);
    }
    for (name, limit) in [FRAMERS[0], FRAMERS[1], FRAMERS[2], FRAMERS[3]] {
        print_case(name, limit, InvalidBytes::Replace, encoding, input);
    }
}

fn print_case(
    name: &str,
    limit: Option<usize>,
    invalid_bytes: InvalidBytes,
    encoding: Option<&str>,
    input: &[u8],
) {
    let framer = match name {
        "lines" => FramerBuilder::lines(),
        "json" => FramerBuilder::json(),
        _ => FramerBuilder::multiline("^S").expect("valid pattern"),
    }
    .invalid_bytes(invalid_bytes);
    let (mut framer, mut label) = match limit {
        Some(limit) => (framer.max_record_len(limit), format!("{name}/{limit}")),
        None => (framer, name.to_owned()),
    };
    if invalid_bytes == InvalidBytes::Replace {
        label.push_str("+replace");
    }
    if let Some(encoding) = encoding {
        framer = framer.encoding(encoding).expect("supported label");
        label.push('@');
        label.push_str(encoding);
    }
    println!(
        "{label}\t{}\t{}\t{}",
        hex(input),
        frame(framer.build(), input, input.len()),
        frame(framer.build(), input, 3)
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
                FrameErrorKind::InvalidEncoding(name) => format!("invalid_encoding {name}"),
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
