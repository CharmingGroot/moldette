//! How the mapper converts text to each schema type, and what `trim` keeps.
//! Each line is a type, `trim`, `lowercase` or `uppercase`, the text, and the
//! result: `none`, or a
//! value written as `str:`, `int:`, `float:` (the bits in hexadecimal),
//! `bool:`, `ts:` (seconds, nanoseconds and offset) or `ip:` (`v4` or `v6`
//! and the octets in hexadecimal). `replace` lines give the pattern and the
//! replacement of the op, then the text and the result, or `-` and the build
//! error: `argument` or `pattern` with the argument name, and the kind of a
//! pattern error. `template` lines give the template of a rule, the fields of
//! the record as a JSON object, and the result or the build error.

use moldette_core::{Field, FieldRecord, OutputSchema, PatternErrorKind, SpecError, Type, Value};
use moldette_mapper::{MapperSpec, Rule};

use crate::json;

const NUMBERS: &[&str] = &[
    "0",
    "-0",
    "+0",
    "42",
    "+42",
    "-42",
    " 1",
    "1 ",
    "1.0",
    "1_000",
    "٣",
    "１",
    "0x10",
    "",
    "-",
    "+",
    "9223372036854775807",
    "9223372036854775808",
    "-9223372036854775808",
    "-9223372036854775809",
    "007",
    "1.",
    ".5",
    ".",
    "1e3",
    "1E+3",
    "1e-3",
    "1e",
    "e3",
    "1.5e308",
    "1e309",
    "-1e309",
    "1e-400",
    "NaN",
    "nan",
    "inf",
    "-inf",
    "infinity",
    "Infinity",
    "1d",
    "1f",
    "0x1p3",
    "1,5",
    "12.50",
    "0.1",
    "0.30000000000000004",
    "123456789012345678901234567890",
    "2.2250738585072011e-308",
    "4.9e-324",
    "2e-324",
    "1.7976931348623157e308",
    "1.7976931348623158e308",
];

const BOOLS: &[&str] = &[
    "true", "false", "True", "FALSE", "1", "0", "yes", " true", "",
];

const TIMESTAMPS: &[&str] = &[
    "2023-11-14T22:13:20Z",
    "2023-11-14t22:13:20z",
    "2023-11-14 22:13:20Z",
    "2023-11-14_22:13:20Z",
    "2023-11-1422:13:20Z",
    "2023-11-14é22:13:20Z",
    "2023-11-14T22:13:20.25+09:00",
    "2023-11-14T22:13:20.123456789123-05:30",
    "2023-11-14T22:13:20.Z",
    "2023-11-14T22:13:20+00:00",
    "2023-11-14T22:13:20-00:00",
    "2023-11-14T22:13:20+23:59",
    "2023-11-14T22:13:20+24:00",
    "2023-11-14T22:13:20+09:60",
    "2023-11-14T22:13:20+0900",
    "2023-11-14T22:13:20",
    "2023-02-29T00:00:00Z",
    "2024-02-29T00:00:00Z",
    "2023-13-01T00:00:00Z",
    "2023-00-01T00:00:00Z",
    "2023-01-00T00:00:00Z",
    "2023-01-01T24:00:00Z",
    "2023-01-01T23:60:00Z",
    "2016-12-31T23:59:60Z",
    "2016-12-31T23:59:60.5Z",
    "2016-12-30T23:59:60Z",
    "2017-01-01T08:59:60+09:00",
    "0000-01-01T00:00:00Z",
    "9999-12-31T23:59:59-23:59",
    "2023-11-14T22:13:20Z ",
    " 2023-11-14T22:13:20Z",
    "+2023-11-14T22:13:20Z",
    "20231114T221320Z",
    "2023-11-14",
    "1700000000",
];

const ADDRESSES: &[&str] = &[
    "10.0.0.1",
    "0.0.0.0",
    "255.255.255.255",
    "256.0.0.1",
    "01.0.0.1",
    "1.0.0.01",
    "0.0.0.00",
    "1.2.3",
    "1.2.3.4.5",
    "1.2.3.4 ",
    " 1.2.3.4",
    "1.2.3.4/24",
    "localhost",
    "",
    "::",
    "::1",
    "1::",
    "::ffff:1.2.3.4",
    "::ffff:102:304",
    "2001:db8::1",
    "2001:DB8::1",
    "2001:db8:0:0:0:0:0:1",
    "2001:db8::1:2:3:4:5:6",
    "2001:db8::1:2:3:4:5:6:7",
    "1:2:3:4:5:6:7:8",
    "1:2:3:4:5:6:7:8:9",
    "1:2:3:4:5:6:1.2.3.4",
    "1:2:3:4:5:6:7:1.2.3.4",
    "::1.2.3.4",
    "1::2::3",
    ":::",
    "12345::",
    "0001::",
    "00001::",
    "fe80::1%1",
    "[::1]",
    "::ffff:001.2.3.4",
    "1.2.3.4::",
];

const TRIM: &[&str] = &[
    " a ",
    "\t\n\u{b}\u{c}\r a \r\n",
    "\u{85}a\u{85}",
    "\u{a0}a\u{a0}",
    "\u{1680}a\u{2000}",
    "\u{200a}a\u{2028}",
    "\u{2029}a\u{202f}",
    "\u{205f}a\u{3000}",
    "\u{200b}a\u{200b}",
    "\u{1c}a\u{1f}",
    "\u{feff}a",
    "a b",
    "   ",
];

const CASES: &[&str] = &[
    "",
    "Example.COM",
    "straße STRASSE",
    "ẞ",
    "İstanbul ı i I",
    "ŉ ǰ ΐ ﬀ ﬃ ﬓ",
    "ǅ ǈ ǋ ǲ",
    "Kelvin \u{212a} Ångström \u{212b}",
    "ΟΔΟΣ ΟΔΟΣ. Σ ΑΣ'Α ΑΣ' ΑΣ\u{ad} ΑΣ\u{307}Α ΑΣ\u{307}",
    "σ ς Σ",
    "aΣb aΣ 1Σ Σa",
    "ᲐᲑᲒ აბგ ႠႡ ⴀⴁ",
    "ᎠᎡ ꭰꭱ",
    "𐐀𐐁 𐐨𐐩 𞤀 𞤢",
    "ǆ ǅ Ǆ",
    "ꞵ Ꞵ ꟀꟁꟂ",
    "日本語 ひらがな 😀 123",
    "\u{345}\u{3b9}",
];

const TEMPLATES: &[(&str, &[(&str, &str)])] = &[
    ("{a}-{b}", &[("a", "x"), ("b", "y")]),
    ("{a}-{b}", &[("a", "x")]),
    ("{a}-{b}", &[("a", ""), ("b", "")]),
    ("{{{a}}}", &[("a", "x")]),
    ("{{a}}", &[]),
    ("", &[]),
    ("{a}{a}", &[("a", "é")]),
    ("{名前}:{a.b}", &[("名前", "😀"), ("a.b", "1")]),
    ("{a", &[]),
    ("{}", &[]),
    ("a}", &[]),
    ("{a}}", &[]),
    ("{a{b}", &[]),
];

const REPLACEMENTS: &[(&str, &str, &[&str])] = &[
    (",", "", &["1,234,567", "", "no commas"]),
    (r"(\d+)-(\d+)", "${2}/${1}", &["10-20 and 3-4", "x-1"]),
    (
        r"(?P<user>\w+)@(?P<host>[\w.]+)",
        "${host}:${user}",
        &["me@example.com", "a@b c@d"],
    ),
    ("(?P<n>a)", "${n}${1}${01}", &["a"]),
    ("(a)|(b)", "[${1}${2}]", &["abc", "xyz"]),
    ("(x)?y", "[${1}]", &["y", "xy"]),
    ("a", "${0}${0}", &["banana"]),
    ("x", "$$", &["axb"]),
    ("x", "$${1}", &["x"]),
    ("é", "e", &["café", "CAFÉ"]),
    ("(?i)é", "e", &["CAFÉ"]),
    (r"\s+", " ", &["a \t\n b", "\u{a0}x\u{3000}y"]),
    ("aa", "b", &["aaa", "aaaa"]),
    ("a|ab", "x", &["ab"]),
    ("ab|a", "x", &["ab"]),
    (r"(?-u:\b)x", "y", &["x x", "xx"]),
    ("^a", "b", &["aaa"]),
    ("(?m)^a", "b", &["a\na"]),
    (".", "_", &["😀é\n"]),
    ("😀", ":)", &["a😀b"]),
    ("a*", "x", &[]),
    ("(?-u:\\b)", "x", &[]),
    ("a|", "x", &[]),
    ("^", "x", &[]),
    (r"[^\s\S]*", "x", &[]),
    ("(?:a|b*)c?", "x", &[]),
    ("(", "x", &[]),
    ("(?=a)", "x", &[]),
    ("(a)", "$1", &[]),
    ("(a)", "${2}", &[]),
    ("(a)", "${name}", &[]),
    ("(a)", "${1", &[]),
    ("(a)", "a$", &[]),
    ("(a)", "${}", &[]),
    ("(a)", "$x", &[]),
    ("(a)", "${-1}", &[]),
    ("(a)", "${ 1}", &[]),
    ("(a)", "${99999999999999999999999}", &[]),
];

pub(crate) fn write() {
    let groups: [(&str, Type, &[&str]); 6] = [
        ("int", Type::Int, NUMBERS),
        ("float", Type::Float, NUMBERS),
        ("bool", Type::Bool, BOOLS),
        ("timestamp", Type::Timestamp, TIMESTAMPS),
        ("ip", Type::Ip, ADDRESSES),
        ("string", Type::String, BOOLS),
    ];
    for (name, ty, texts) in groups {
        let spec = spec(ty, Rule::new("v", "v"));
        for text in texts {
            println!("{name}\t{}\t{}", json(text), result(&spec, text));
        }
    }
    let spec = spec(Type::String, Rule::new("v", "v").trim());
    for text in TRIM {
        println!("trim\t{}\t{}", json(text), result(&spec, text));
    }
    for (name, rule) in [
        ("lowercase", Rule::new("v", "v").lowercase()),
        ("uppercase", Rule::new("v", "v").uppercase()),
    ] {
        let converted = self::spec(Type::String, rule);
        for text in CASES {
            println!("{name}\t{}\t{}", json(text), result(&converted, text));
        }
    }
    for (template, fields) in TEMPLATES {
        let object: serde_json::Map<String, serde_json::Value> = fields
            .iter()
            .map(|&(name, value)| (name.to_owned(), value.into()))
            .collect();
        let prefix = format!(
            "template\t{}\t{}",
            json(template),
            serde_json::Value::Object(object)
        );
        let built = MapperSpec::builder(schema(Type::String))
            .rule(Rule::template("v", *template))
            .build();
        match built {
            Ok(spec) => {
                let mut record = FieldRecord::new();
                for &(name, value) in *fields {
                    record.insert(name, value);
                }
                let value = match spec.map(&record).get("v") {
                    None => "none".to_owned(),
                    Some(Value::Str(s)) => format!("str:{}", json(s)),
                    Some(other) => panic!("unexpected value {other:?}"),
                };
                println!("{prefix}\t{value}");
            }
            Err(SpecError::InvalidArgument { name, .. }) => {
                println!("{prefix}\terror argument {name}");
            }
            Err(other) => panic!("unexpected error {other:?}"),
        }
    }
    for (pattern, with, texts) in REPLACEMENTS {
        let built = MapperSpec::builder(schema(Type::String))
            .rule(Rule::new("v", "v").replace(*pattern, *with))
            .build();
        let prefix = format!("replace\t{}\t{}", json(pattern), json(with));
        match built {
            Ok(spec) => {
                for text in *texts {
                    println!("{prefix}\t{}\t{}", json(text), result(&spec, text));
                }
            }
            Err(SpecError::InvalidArgument { name, .. }) => {
                println!("{prefix}\t-\terror argument {name}");
            }
            Err(SpecError::InvalidPattern { name, kind, .. }) => {
                println!("{prefix}\t-\terror pattern {name} {}", pattern_kind(kind));
            }
            Err(other) => panic!("unexpected error {other:?}"),
        }
    }
}

pub(crate) fn pattern_kind(kind: PatternErrorKind) -> &'static str {
    match kind {
        PatternErrorKind::Syntax => "syntax",
        PatternErrorKind::LookAround => "look_around",
        PatternErrorKind::Backreference => "backreference",
        PatternErrorKind::AtomicGroup => "atomic_group",
        PatternErrorKind::NestedRepetition => "nested_repetition",
        PatternErrorKind::Limit => "limit",
        PatternErrorKind::CaptureGroups => "capture_groups",
        _ => panic!("unexpected kind {kind:?}"),
    }
}

fn schema(ty: Type) -> OutputSchema {
    OutputSchema::builder("cases", 1)
        .field(Field::new("v", ty))
        .build()
        .expect("valid schema")
}

fn spec(ty: Type, rule: Rule) -> MapperSpec {
    MapperSpec::builder(schema(ty))
        .rule(rule)
        .build()
        .expect("valid rule")
}

fn result(spec: &MapperSpec, text: &str) -> String {
    let mut record = FieldRecord::new();
    record.insert("v", text);
    match spec.map(&record).get("v") {
        None => "none".to_owned(),
        Some(Value::Str(s)) => format!("str:{}", json(s)),
        Some(Value::Int(v)) => format!("int:{v}"),
        Some(Value::Float(v)) => format!("float:{:016x}", v.to_bits()),
        Some(Value::Bool(v)) => format!("bool:{v}"),
        Some(Value::Timestamp(t)) => {
            format!("ts:{},{},{}", t.seconds(), t.nanos(), t.offset_seconds())
        }
        Some(Value::Ip(std::net::IpAddr::V4(a))) => format!("ip:v4:{}", hex(&a.octets())),
        Some(Value::Ip(std::net::IpAddr::V6(a))) => format!("ip:v6:{}", hex(&a.octets())),
        Some(other) => panic!("unexpected value {other:?}"),
    }
}

fn hex(octets: &[u8]) -> String {
    octets.iter().map(|b| format!("{b:02x}")).collect()
}
