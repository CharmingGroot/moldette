//! What expressions give for one record. The first line has the fields of the
//! record as a JSON object. Each other line is a field type, the expression
//! as JSON and the result: the type and the value, `none`, `emptied:` with the
//! cause or `error:` with the kind.

use moldette_core::Type::{self, Bool, Float, Int, Ip, String, Timestamp};
use moldette_core::{ExpressionErrorKind, Field, FieldRecord, OutputSchema, SpecError, Value};
use moldette_mapper::{MapperSpec, Rule};
use moldette_spec::json::JsonValue;

use crate::json;
use crate::mapper::pattern_kind;

const RECORD: &[(&str, &str)] = &[
    ("price", "19.99"),
    ("quantity", "3"),
    ("amount", "50"),
    ("bad", "abc"),
    ("status", "paid"),
    ("empty", ""),
    ("blank", " "),
    ("order id", "A-1"),
    ("if", "x"),
    ("note", "id #7: load 93.5%"),
    ("sent", "2026-12-24T10:00:00+09:00"),
    ("due", "2026-12-24T01:00:01Z"),
    ("day", "24/12/2026 10:00"),
    ("max", "9223372036854775807"),
    ("min", "-9223372036854775808"),
    ("zero", "0"),
    ("gift", "true"),
    ("addr", "10.0.0.1"),
    ("name", " Mina "),
    ("r", "raw"),
    ("trim", "t"),
];

const LITERALS: &[(Type, &str)] = &[
    (Int, "0"),
    (Int, "42"),
    (Int, "007"),
    (Int, "-9223372036854775808"),
    (Int, "9223372036854775807"),
    (Int, "9223372036854775808"),
    (Int, "-(9223372036854775808)"),
    (Int, "--9223372036854775808"),
    (Int, "--5"),
    (Int, "- 5"),
    (Float, "1.5"),
    (Float, "1e3"),
    (Float, "1.5E-2"),
    (Float, "1e+400"),
    (Float, "1."),
    (Float, ".5"),
    (Float, "1.5.2"),
    (Int, "10ms"),
    (Int, "1_000"),
    (Bool, "1in [1]"),
    (Float, "3"),
    (Float, "9007199254740993"),
    (Bool, "true"),
    (Bool, "false"),
    (String, "null"),
    (String, r#""a b""#),
    (String, "'a b'"),
    (String, r#"'say "hi"'"#),
    (String, r#""\\ \" \' \` \t""#),
    (String, r#""\u{41}\u{1F600}""#),
    (String, r#""\u{}""#),
    (String, r#""\u{D800}""#),
    (String, r#""\u{0000041}""#),
    (String, r#""\u0041""#),
    (String, r#""\d""#),
    (String, r#"r"\d""#),
    (String, r#"r'"'"#),
    (String, r#""a"#),
    (String, r#""""#),
    (String, r#""주문""#),
];

const FIELDS: &[(Type, &str)] = &[
    (String, "status"),
    (String, " \t\r\nstatus\n"),
    (String, "missing"),
    (String, "empty"),
    (String, "`order id`"),
    (String, "`status`"),
    (String, r#"`missing \` one`"#),
    (String, "``"),
    (String, "`if`"),
    (String, "if"),
    (String, "let"),
    (String, "case"),
    (String, "r"),
    (String, "trim"),
    (String, "trim(trim)"),
    (String, "trim (name)"),
    (String, "주문"),
    (String, "order-id"),
    (String, "a.b"),
    (String, "@a"),
    (String, ""),
    (String, "status status"),
    (String, "# note"),
    (String, "status // note"),
];

const RESULT_AND_FIELD_TYPE: &[(Type, &str)] = &[
    (Int, "quantity"),
    (Float, "price"),
    (Int, "bad"),
    (Int, "price"),
    (Bool, "gift"),
    (Ip, "addr"),
    (Timestamp, "sent"),
    (Timestamp, "day"),
    (Int, "float(quantity)"),
    (String, "int(quantity)"),
    (String, "true"),
    (Bool, "1"),
    (Timestamp, "1"),
    (Ip, "timestamp(sent)"),
    (Int, "missing"),
];

const ARITHMETIC: &[(Type, &str)] = &[
    (Int, "1 + 2 * 3"),
    (Int, "(1 + 2) * 3"),
    (Int, "10 - 4 - 3"),
    (Float, "8 / 4 / 2"),
    (Int, "2 * 7 % 4"),
    (Int, "2 * (7 % 4)"),
    (Int, "-2 * -3"),
    (Int, "1-1"),
    (Int, "1 -1"),
    (Float, "5 / 2"),
    (Int, "5 / 5"),
    (Int, "7 % 3"),
    (Int, "-7 % 3"),
    (Int, "7 % -3"),
    (Int, "7 % 0"),
    (Int, "int(min) % -1"),
    (Float, "7.0 % 2"),
    (Float, "1 / 0"),
    (Float, "0.0 / 0"),
    (Float, "1e308 * 10"),
    (Int, "int(max) + 1"),
    (Int, "int(min) - 1"),
    (Int, "int(max) * 2"),
    (Int, "-int(min)"),
    (Float, "int(max) + 1.0"),
    (Float, "1 + 0.5"),
    (Float, "0.1 + 0.2"),
    (Float, "0.0 * -1"),
    (Float, "-0.0"),
    (Float, "float(price) * float(quantity)"),
    (Float, "float(amount) - float(price)"),
    (Int, "price + quantity"),
    (String, r#"status + "x""#),
    (Float, "price * 2"),
    (Int, "true + 1"),
    (Int, "-status"),
    (Int, "1 +"),
    (Int, "+1"),
    (Int, "(1"),
    (Int, "1)"),
    (Int, "()"),
];

const COMPARISON: &[(Type, &str)] = &[
    (Bool, "1 == 1.0"),
    (Bool, "1 != 2"),
    (Bool, "2 > 1"),
    (Bool, "2 >= 2"),
    (Bool, "1 < 0.5"),
    (Bool, "2 <= 1"),
    (Bool, "0.0 == -0.0"),
    (Bool, "9007199254740993 == 9007199254740992.0"),
    (Bool, "9007199254740993 == 9007199254740992"),
    (Bool, r#"status == "paid""#),
    (Bool, r#"status == "Paid""#),
    (Bool, r#"name == "Mina""#),
    (Bool, r#"empty == """#),
    (Bool, r#"missing == """#),
    (Bool, "status == 200"),
    (Bool, "price > quantity"),
    (Bool, "price > 10"),
    (Bool, "true > false"),
    (Bool, "true == bool(gift)"),
    (Bool, r#"ip(addr) < ip("10.0.0.2")"#),
    (Bool, "timestamp(sent) < timestamp(due)"),
    (
        Bool,
        r#"timestamp("2026-12-24T10:00:01+09:00") == timestamp(due)"#,
    ),
    (Bool, r#"ip("::ffff:10.0.0.1") == ip(addr)"#),
    (Bool, r#"ip("0:0::1") == ip("::1")"#),
    (Bool, "1 < 2 < 3"),
    (Bool, "1 == 1 == true"),
    (Bool, "(1 == 1) == true"),
    (Bool, r#"status in ["open", "paid"]"#),
    (Bool, "status in ['open']"),
    (Bool, "int(quantity) in [1, 3.0]"),
    (Bool, "int(quantity) in [-3]"),
    (Bool, "true in [false, true]"),
    (Bool, r#"missing in ["a"]"#),
    (Bool, "int(bad) in [1]"),
    (Bool, "status in []"),
    (Bool, r#"status in ["a",]"#),
    (Bool, "status in [name]"),
    (Bool, r#"status in "paid""#),
    (Bool, r#"status in ["a", 1]"#),
    (Bool, r#"!(status in ["open"])"#),
];

const LOGIC: &[(Type, &str)] = &[
    (Bool, "true || false && false"),
    (Bool, "(true || false) && false"),
    (Bool, "!false"),
    (Bool, "!!true"),
    (Bool, "!true == false"),
    (Bool, "1 == 1 && 2 == 2 && 3 == 4"),
    (Bool, "status && true"),
    (Bool, "!status"),
    (Bool, "1 || true"),
    (Bool, "true & false"),
    (Bool, "true and false"),
    (Bool, "not true"),
    (Bool, r#"!(missing == "x")"#),
    (Bool, r#"missing == "x" && status == "no""#),
    (Bool, r#"status == "no" && missing == "x""#),
    (Bool, r#"missing == "x" && status == "paid""#),
    (Bool, r#"missing == "x" || status == "paid""#),
    (Bool, r#"missing == "x" || status == "no""#),
    (Bool, r#"int(bad) == 1 && missing == "x""#),
    (Bool, r#"missing == "x" && int(bad) == 1"#),
    (Bool, "int(bad) == 1 || int(quantity) == 3"),
];

const FALLBACK: &[(Type, &str)] = &[
    (Float, "float(price) ?? float(amount)"),
    (Float, "float(bad) ?? float(amount)"),
    (Float, "float(missing) ?? float(amount)"),
    (Float, "float(bad) ?? float(missing)"),
    (Float, "float(missing) ?? float(bad)"),
    (Float, "float(missing) ?? float(missing)"),
    (Float, "price ?? amount"),
    (Float, "missing ?? amount"),
    (Float, "bad ?? amount"),
    (Int, r#"int(extract(note, "x(y)")) ?? int(bad)"#),
    (Int, r#"int(bad) ?? int(extract(note, "x(y)"))"#),
    (Int, "int(bad) ?? int(missing) ?? 7"),
    (Float, "float(price) * float(quantity) ?? 0"),
    (Float, "float(missing) * 2 ?? 1"),
    (Float, "1 + int(missing) ?? 2"),
    (Bool, "int(missing) ?? 0 > 100"),
    (Bool, "int(quantity) ?? 0 > 2"),
    (Int, "int(missing) ?? 1.5"),
    (Float, "int(quantity) ?? 1.5"),
    (String, r#"int(quantity) ?? "x""#),
    (String, r#"empty ?? "none""#),
    (String, r#"empty_as_none(empty) ?? "none""#),
    (Bool, "(int(bad) > 1) ?? false"),
];

const CHOICE: &[(Type, &str)] = &[
    (String, r#"if(int(quantity) >= 100, "bulk", "retail")"#),
    (String, r#"if(int(bad) >= 100, "bulk", "retail")"#),
    (String, r#"if(int(missing) >= 100, "bulk", "retail")"#),
    (
        String,
        r#"if((int(bad) >= 100) ?? false, "bulk", "retail")"#,
    ),
    (String, "if(true, status, missing)"),
    (String, "if(false, status, missing)"),
    (Int, "if(true, 1, int(bad))"),
    (Float, "if(true, 1, 1.5)"),
    (Int, "if(true, 1, 1.5)"),
    (String, r#"if(true, 1, "a")"#),
    (String, r#"if(status, "a", "b")"#),
    (String, r#"if(true, "a")"#),
    (String, "if(exists(bad), bad, status)"),
    (Bool, "exists(empty)"),
    (Bool, "exists(missing)"),
    (Bool, "exists(`order id`)"),
    (Bool, r#"exists("status")"#),
    (Bool, "exists(trim(status))"),
    (Bool, "exists(status, name)"),
];

const CONVERSIONS: &[(Type, &str)] = &[
    (Int, r#"int("+5")"#),
    (Int, r#"int(" 5")"#),
    (Int, r#"int(trim(" 5"))"#),
    (Int, "int(3.0)"),
    (Int, "int(-0.0)"),
    (Int, "int(3.5)"),
    (Int, "int(1e19)"),
    (Int, "int(9223372036854775807.0)"),
    (Int, "int(-9223372036854775808.0)"),
    (Int, "int(true)"),
    (Float, r#"float("1e3")"#),
    (Float, r#"float("nan")"#),
    (Float, "float(5)"),
    (Float, "float(true)"),
    (Bool, r#"bool("TRUE")"#),
    (Bool, "bool(1)"),
    (Ip, r#"ip("300.1.1.1")"#),
    (String, "string(42)"),
    (String, "string(1.0)"),
    (String, "string(0.00001)"),
    (String, "string(0.000001)"),
    (String, "string(1e15)"),
    (String, "string(1e16)"),
    (String, "string(-0.0)"),
    (String, "string(true)"),
    (String, "string(status)"),
    (String, r#"string(ip("0:0:0::1"))"#),
    (
        String,
        r#"string(timestamp("2026-12-24t10:00:00.500+09:00"))"#,
    ),
    (String, "string()"),
    (Timestamp, "timestamp(sent)"),
    (Timestamp, "timestamp(day)"),
    (
        Timestamp,
        r#"timestamp(day, formats=["[day]/[month]/[year] [hour]:[minute]"])"#,
    ),
    (
        Timestamp,
        r#"timestamp(day, formats=["[year]", "[day]/[month]/[year] [hour]:[minute]"], offset="+09:00")"#,
    ),
    (
        Timestamp,
        r#"timestamp(day, time_zone="Asia/Seoul", formats=["[day]/[month]/[year] [hour]:[minute]"])"#,
    ),
    (
        Timestamp,
        r#"timestamp("12-24", formats=["[month]-[day]"], year=2026)"#,
    ),
    (
        Timestamp,
        r#"timestamp("12-24", formats=["[month]-[day]"])"#,
    ),
    (Timestamp, r#"timestamp(status, formats=["[year]"])"#),
    (Timestamp, "timestamp(day, formats=[])"),
    (Timestamp, r#"timestamp(day, formats="[year]")"#),
    (Timestamp, "timestamp(day, formats=[1])"),
    (Timestamp, r#"timestamp(day, formats=["[nope]"])"#),
    (Timestamp, "timestamp(day, year=2026)"),
    (
        Timestamp,
        r#"timestamp(day, formats=["[year]"], formats=["[year]"])"#,
    ),
    (
        Timestamp,
        r#"timestamp(day, formats=["[year]"], zone="UTC")"#,
    ),
    (
        Timestamp,
        r#"timestamp(day, formats=["[year]"], year="2026")"#,
    ),
    (
        Timestamp,
        r#"timestamp(day, formats=["[year]"], year=4294967298)"#,
    ),
    (
        Timestamp,
        r#"timestamp(day, formats=["[year]"], offset="+09:00", time_zone="Asia/Seoul")"#,
    ),
    (Timestamp, r#"timestamp(formats=["[year]"], day)"#),
    (Timestamp, r#"timestamp(day, formats=["[year]"] ?? 1)"#),
    (String, r#"trim(name, a="b")"#),
];

const TEXTS: &[(Type, &str)] = &[
    (String, "trim(name)"),
    (String, r#"uppercase("straße")"#),
    (String, r#"lowercase("ΑΣ")"#),
    (String, "empty_as_none(empty)"),
    (String, "empty_as_none(blank)"),
    (String, "trim(1)"),
    (String, r#"split(`order id`, "-", 0)"#),
    (Int, r#"split(`order id`, "-", 1)"#),
    (String, r#"split(`order id`, "-", 2)"#),
    (String, r#"split(`order id`, "", 0)"#),
    (String, r#"split(`order id`, "ab", 0)"#),
    (String, r#"split(`order id`, "-", -1)"#),
    (String, "split(`order id`, status, 0)"),
    (String, r#"split(`order id`, "-")"#),
    (String, r#"split(`order id`, ("-"), (0))"#),
    (Float, r#"extract(note, r"load ([0-9.]+)%")"#),
    (Float, r#"extract(note, "load ([0-9.]+)%")"#),
    (String, r#"extract(note, "none(x)")"#),
    (String, r#"extract(note, "a")"#),
    (String, r#"extract(note, "(")"#),
    (String, r#"extract(note, "(a)(?=b)")"#),
    (String, r#"extract(missing, "(a)")"#),
    (String, "extract(note, status)"),
    (String, r#"replace(status, "a", "o")"#),
    (String, r#"replace(status, r"(a)", "<${1}>")"#),
    (String, r#"replace(status, "a*", "o")"#),
    (String, r#"replace(status, "a", "$1")"#),
    (String, r#"concat(trim(name), " ", status)"#),
    (String, "concat(status)"),
    (String, "concat()"),
    (String, "concat(status, missing)"),
    (String, r#"concat(missing, extract(note, "none(x)"))"#),
    (String, r#"concat(extract(note, "none(x)"), missing)"#),
    (String, "concat(status, 1)"),
    (String, "concat(status, string(1))"),
    (Bool, r#"matches(status, "^pa")"#),
    (Bool, r#"matches(status, "^PA")"#),
    (Bool, r#"matches(missing, "a")"#),
    (Bool, r#"matches(status, "[")"#),
    (Bool, r#"matches(status, "a++")"#),
    (Bool, r#"matches(int(quantity), "3")"#),
];

const ROUND: &[(Type, &str)] = &[
    (Int, "round(2.5)"),
    (Int, "round(-2.5)"),
    (Int, "round(0.49999999999999994)"),
    (Int, "round(4503599627370497.0)"),
    (Float, "round(0.125, 2)"),
    (Float, "round(-0.125, 2)"),
    (Float, "round(2.675, 2)"),
    (Float, "round(1.005, 2)"),
    (Float, "round(0.285, 2)"),
    (Float, "round(1.115, 2)"),
    (Int, "round(-0.4)"),
    (Int, "round(7)"),
    (Float, "round(7)"),
    (Float, "round(7, 0)"),
    (Float, "round(2.5, 0)"),
    (Float, "round(-0.4, 0)"),
    (Float, "round(1e300, 15)"),
    (Float, "round(0.000000000000000499, 15)"),
    (Int, "round(9007199254740993)"),
    (Float, "round(9007199254740993, 0)"),
    (Int, "round(1e300)"),
    (Int, "round(9223372036854775807.0)"),
    (Int, "round(-9223372036854775808.0)"),
    (Int, "round(1e300) ?? 1"),
    (String, "string(round(93.4))"),
    (Int, "round(float(missing))"),
    (Int, "round(float(bad))"),
    (Float, "round(float(price) * float(quantity), 1)"),
    (Int, "int(round(float(price)))"),
    (Float, "round(price)"),
    (Float, "round(1.5, 16)"),
    (Float, "round(1.5, -1)"),
    (Float, "round(1.5, 1.0)"),
    (Float, "round(1.5, int(quantity))"),
    (Float, "round(1.5, 1, 2)"),
    (Int, "round(1.5, 1)"),
    (Int, "floor(2.7)"),
    (Int, "floor(-2.1)"),
    (Int, "floor(-0.0)"),
    (Int, "floor(9007199254740993)"),
    (Int, "floor(9223372036854775807.0)"),
    (Int, "floor(-9223372036854775808.0)"),
    (Int, "floor(float(quantity) / 2)"),
    (Int, "floor(float(missing))"),
    (Int, "floor(price)"),
    (Int, "floor(2.7, 1)"),
    (Int, "ceil(2.1)"),
    (Int, "ceil(-2.7)"),
    (Int, "ceil(-0.5)"),
    (Int, "ceil(9007199254740993)"),
    (Int, "ceil(-9223372036854775809.0)"),
    (Int, "ceil(1e19)"),
    (Int, "ceil(float(quantity) / 2)"),
    (Int, "ceil(status)"),
    (Int, "ceil()"),
];

const SECONDS: &[(Type, &str)] = &[
    (Float, "seconds_between(timestamp(sent), timestamp(due))"),
    (Float, "seconds_between(timestamp(due), timestamp(sent))"),
    (Float, "seconds_between(timestamp(sent), timestamp(sent))"),
    (
        Float,
        r#"seconds_between(timestamp("2026-12-24T01:00:00.750Z"), timestamp("2026-12-24T10:00:02.5+09:00"))"#,
    ),
    (
        Float,
        r#"seconds_between(timestamp("2026-12-24T01:00:01.999999999Z"), timestamp("2026-12-24T01:00:02Z"))"#,
    ),
    (
        Float,
        r#"seconds_between(timestamp("0001-01-01T00:00:00Z"), timestamp("9999-12-31T23:59:59.999999999Z"))"#,
    ),
    (
        Float,
        r#"seconds_between(timestamp("2025-12-24T01:00:01Z"), timestamp("2026-06-24T01:00:01.123456789Z"))"#,
    ),
    (
        Int,
        "floor(seconds_between(timestamp(due), timestamp(sent)) / 3600)",
    ),
    (Float, "seconds_between(timestamp(missing), timestamp(bad))"),
    (Float, "seconds_between(timestamp(bad), timestamp(missing))"),
    (
        Float,
        "seconds_between(timestamp(sent), timestamp(missing)) ?? 0.0",
    ),
    (Int, "seconds_between(timestamp(sent), timestamp(due))"),
    (Float, "seconds_between(sent, due)"),
    (Float, "seconds_between(timestamp(sent), 5)"),
    (Float, "seconds_between(timestamp(sent))"),
    (Float, "timestamp(due) - timestamp(sent)"),
    (Timestamp, "timestamp(due) + 60"),
];

const CALLS: &[(Type, &str)] = &[
    (String, "lookup(status)"),
    (String, "Trim(status)"),
    (String, "not(true)"),
    (String, "`trim`(status)"),
    (String, "trim(status,)"),
    (String, "trim(,status)"),
    (String, "trim(status"),
    (String, "trim(status) name"),
    (String, r#"status ? "a" : "b""#),
    (String, "{status}"),
    (String, "status | trim"),
    (String, r#"trim(status = "x")"#),
    (Bool, r#"status = "paid""#),
];

/// Expressions at and beyond the limits.
fn limits() -> Vec<(Type, std::string::String)> {
    let sum = |terms: usize| vec!["1"; terms].join("+");
    let around = |open: &str, inner: &str, close: &str, times: usize| {
        open.repeat(times) + inner + &close.repeat(times)
    };
    let list = |items: usize| format!("1 in [{}]", vec!["1"; items].join(","));
    vec![
        (Int, around("(", "1", ")", 63)),
        (Int, around("(", "1", ")", 64)),
        (Bool, around("!", "true", "", 63)),
        (Bool, around("!", "true", "", 64)),
        (String, around("trim(", "status", ")", 63)),
        (String, around("trim(", "status", ")", 64)),
        (Int, sum(64)),
        (Int, sum(65)),
        (Int, format!("({}) + ({})", sum(63), sum(62))),
        (Int, format!("({}) + ({})", sum(62), sum(62))),
        (Bool, around("true || ", "true", "", 63)),
        (Bool, around("true || ", "true", "", 64)),
        (Bool, around("false || ", "true", "", 499)),
        (Bool, around("true && ", "true", "", 500)),
        (Bool, around("true && (", "true", ")", 31)),
        (Bool, around("true && (", "true", ")", 32)),
        (Bool, format!("{} && true", around("!", "true", "", 62))),
        (
            Bool,
            format!("true && true && {}", around("!", "true", "", 63)),
        ),
        (Bool, around("true && true || ", "true", "", 200)),
        (Bool, around("false && status || ", "true", "", 100)),
        (Float, around("1 ?? ", "1.5", "", 63)),
        (Int, around("- ", "1", "", 64)),
        (Int, around("- ", "1", "", 65)),
        (Bool, list(998)),
        (Bool, list(999)),
        (String, around("\"", &"a".repeat(65_534), "\"", 1)),
        (String, around("\"", &"a".repeat(65_535), "\"", 1)),
    ]
}

pub(crate) fn write() {
    let fields = RECORD
        .iter()
        .map(|(name, text)| format!("{}: {}", json(name), json(text)));
    println!("record\t{{{}}}", fields.collect::<Vec<_>>().join(", "));
    let groups = [
        LITERALS,
        FIELDS,
        RESULT_AND_FIELD_TYPE,
        ARITHMETIC,
        COMPARISON,
        LOGIC,
        FALLBACK,
        CHOICE,
        CONVERSIONS,
        TEXTS,
        ROUND,
        SECONDS,
        CALLS,
    ];
    for (ty, text) in groups.into_iter().flatten() {
        println!("{ty}\t{}\t{}", json(text), result(*ty, text));
    }
    for (ty, text) in limits() {
        println!("{ty}\t{}\t{}", json(&text), result(ty, &text));
    }
}

fn result(ty: Type, text: &str) -> std::string::String {
    let schema = OutputSchema::builder("cases", 1)
        .field(Field::new("v", ty))
        .build()
        .expect("valid schema");
    let spec = match MapperSpec::builder(schema)
        .rule(Rule::expression("v", text))
        .build()
    {
        Ok(spec) => spec,
        Err(SpecError::InvalidExpression { error, .. }) => {
            return format!("error:{}", error_kind(error.kind()));
        }
        Err(other) => panic!("unexpected error {other:?}"),
    };
    let mut record = FieldRecord::new();
    for (name, text) in RECORD {
        record.insert(*name, *text);
    }
    let mapped = spec.map(&record);
    if let Some(field) = mapped.emptied().next() {
        return format!("emptied:{}", field.by());
    }
    let Some(value) = mapped.get("v") else {
        return "none".into();
    };
    let written = serde_json::to_string(&JsonValue::new(value)).expect("value as JSON");
    match value {
        Value::Str(_) => format!("{ty}:{written}"),
        _ => format!("{ty}:{}", written.trim_matches('"')),
    }
}

fn error_kind(kind: ExpressionErrorKind) -> &'static str {
    match kind {
        ExpressionErrorKind::Syntax => "syntax",
        ExpressionErrorKind::Type => "type",
        ExpressionErrorKind::Argument => "argument",
        ExpressionErrorKind::Limit => "limit",
        ExpressionErrorKind::Pattern(kind) => pattern_kind(kind),
        _ => panic!("unexpected kind {kind:?}"),
    }
}
