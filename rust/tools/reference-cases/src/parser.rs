//! How the parser reads records. `S` lines give a spec as JSON and `ok` or
//! `error`; `R` lines give a record and the result: `malformed`, or the
//! texts in record order and the lists of the declared fields.

use moldette_core::FieldRecord;
use moldette_parser::{Format, ParserSpec, ValueEnd};
use serde_json::{Value, json};

use crate::json;

fn deep(levels: usize) -> String {
    format!(
        "{{\"id\":\"1\",\"skip\":{}1{},\"obj\":{}2{}}}",
        "[".repeat(levels),
        "]".repeat(levels),
        "[".repeat(levels),
        "]".repeat(levels)
    )
}

fn cases() -> Vec<(Value, Vec<String>)> {
    let json_spec = json!({
        "format": "json",
        "fields": [["id", "/id"], ["name", "/name"], ["n", "/n"], ["obj", "/obj"], ["arr", "/arr"],
                   ["deep", "/a/b/c"], ["second", "/arr/1"], ["doc", ""], ["slash", "/k~1x"],
                   ["tilde", "/k~0x"], ["skus", "/items/-/sku"], ["weird", "/w\u{e9}ird"]],
    });
    let json_records = [
        r#"{"id":"A-1","name":"x","n":1.50,"obj":{ "a" : [1, 2] },"arr":[0,"two",null]}"#,
        r#"  {"id":"A-1"}  "#,
        "\t{\"id\":\"A-1\"}\r\n",
        r#"{"id":"caf\u00e9","name":"\ud83d\ude00","n":-0,"obj":1e5}"#,
        r#"{"id":"\ud800"}"#,
        r#"{"id":"\udc00x"}"#,
        r#"{"id":"\ud800\u0041"}"#,
        r#"{"\ud800":1,"id":"A"}"#,
        r#"{"skip":{"\ud800":1},"id":"A"}"#,
        r#"{"skip":"\ud800","id":"A"}"#,
        r#"{"a":{"\ud800":1}}"#,
        r#"{"id":"A","id":"B","name":null,"name":"later"}"#,
        r#"{"a":{"b":{"c":"deep"}},"a":{"b":{"c":"again"}}}"#,
        r#"{"k/x":"slash","k~x":"tilde","wéird":"w"}"#,
        r#"{"items":[{"sku":"S-1"},{"sku":null},{},{"sku":2},{"sku":"S-3"}]}"#,
        r#"{"items":[]}"#,
        r#"{"items":{"sku":"x"}}"#,
        r#"{"arr":"not an array","obj":"x"}"#,
        r#"{"id":"A",}"#,
        r#"{"id":"A"} // comment"#,
        r#"{'id':'A'}"#,
        r#"{"n":NaN}"#,
        r#"{"n":01}"#,
        r#"{"n":1.}"#,
        r#"{"n":.5}"#,
        r#"{"n":+1}"#,
        "{\"id\":\"a\u{1}b\"}",
        r#"{"id":"\x41"}"#,
        r#"{"id":"\u12"}"#,
        r#"{"id":"A""#,
        "",
        "   ",
        "[]",
        "1",
        r#""text""#,
        "null",
        "{} {}",
        "{} x",
        "{}]",
        "\u{feff}{\"id\":\"A\"}",
        "{\"id\":\"A\"}\u{feff}",
        r#"{"id":"A"}"#,
        "{\"id\"\u{a0}:\"A\"}",
        r#"{"n":nulls}"#,
        r#"{"n":true,"name":false}"#,
        r#"{"id":"A","arr":[1,[2,[3]],{"x":[4]}]}"#,
    ];
    let long_number = format!("{{\"n\":{}}}", "9".repeat(2000));
    let mut json_records: Vec<String> = json_records.iter().map(|r| (*r).to_owned()).collect();
    json_records.push(long_number);
    json_records.push(deep(300));
    json_records.push(deep(2000));

    vec![
        (json_spec, json_records),
        (
            json!({"format": "json", "fields": [["id", "/id"], ["body", "/body"]], "empty_as_none": true, "none_values": ["-", "null"]}),
            vec![
                r#"{"id":"","body":"-"}"#.into(),
                r#"{"id":"null","body":"x"}"#.into(),
                r#"{"id":null}"#.into(),
            ],
        ),
        (
            json!({"format": "kv", "pair": " ", "kv": "=", "fields": [["a", "a"], ["b", "b"], ["c", "c"], ["a2", "a"]]}),
            vec![
                "a=1 b=2 c=3".into(),
                "  a=1   b=\"two words\" ".into(),
                "a b=2 a=3".into(),
                "a=1 a=2".into(),
                "a=\"x\\\"y\\\\z\\u00e9\\ud83d\\ude00\"".into(),
                "a=\"\\ud800\"".into(),
                "a=\"\\udc00\"".into(),
                "a=\"\\q\"".into(),
                "a=\"open".into(),
                "a=\"x\"y".into(),
                "=1".into(),
                "a==1".into(),
                "a=1\r\n".into(),
                "a=1\n".into(),
                "a=1\r".into(),
                "".into(),
                "a=".into(),
                "a=\"\"".into(),
            ],
        ),
        (
            json!({"format": "kv", "pair": ";", "kv": ":", "fields": [["a", "a"], ["b", "b"]]}),
            vec!["a:1;b:x y".into(), ";;a:1;;".into(), "a:\"1;2\";b:3".into()],
        ),
        (
            json!({"format": "delimited", "delimiter": ",", "fields": [["c0", "0"], ["c2", "2"], ["again", "0"], ["far", "10"]]}),
            vec![
                "a,b,c".into(),
                "a".into(),
                "a,,c".into(),
                "\"a,1\",b,\"c\"\"d\"".into(),
                "\"a\"x,b".into(),
                "a,\"b".into(),
                "a,b,\"\"".into(),
                "a,b,c\r\n".into(),
                "\"\"".into(),
                "".into(),
                "a,b,c,d,e,f,g,h,i,j,k".into(),
                "é,ü,日本".into(),
                "a, \"b,1\", c".into(),
                " \"a\"\t,b,\t \"c\"\"d\"  \r\n".into(),
                "a, \"b\" x,c".into(),
                "a, \"b,c".into(),
                "a, b \"x\" ,\u{a0}\"c\"".into(),
                "a, ,  ".into(),
            ],
        ),
        (
            json!({"format": "delimited", "delimiter": "\t", "fields": [["c0", "0"], ["c1", "1"]]}),
            vec!["a\tb".into(), "a,b\tc".into(), " \"a\tx\" \t\t\"b\"".into()],
        ),
        (
            json!({"format": "delimited", "delimiter": " ", "fields": [["c0", "0"], ["c1", "1"], ["c2", "2"]]}),
            vec!["a  \"b c\" d".into(), "\t\"a b\"\t c".into()],
        ),
        (
            json!({"format": "regex", "pattern": r"^(?P<ip>\S+) (?P<user>\w+)?(?: (?P<n>\d+))?$", "fields": [["ip", "ip"], ["user", "user"], ["n", "n"]]}),
            vec![
                "10.0.0.1 bob 42".into(),
                "10.0.0.1 ".into(),
                "10.0.0.1 ünï ٣".into(),
                "no".into(),
                "1.2.3.4 a 5\n".into(),
            ],
        ),
        (
            json!({"format": "regex", "pattern": r"(?P<word>\w+)", "fields": [["word", "word"]]}),
            vec!["  héllo world".into(), "!!!".into()],
        ),
        (
            json!({"format": "delimited", "delimiter": "|", "fields": [["id", "0"]],
                   "bodies": [["1", {"format": "json", "fields": [["sku", "/sku"], ["tags", "/tags/-"]]}],
                              ["2", {"format": "kv", "pair": " ", "kv": "=", "fields": [["note", "note"]]}]]}),
            vec![
                "A-1|{\"sku\":\"S\",\"tags\":[\"x\",\"y\"]}|note=gift".into(),
                "A-2||".into(),
                "A-3|{bad}|note=x".into(),
                "A-4|{\"sku\":1}|=bad".into(),
                "A-5|\"{\"\"sku\"\":\"\"q\"\"}\"|note=\"a b\"".into(),
            ],
        ),
        (json!({"format": "json", "fields": [["x", "a"]]}), vec![]),
        (
            json!({"format": "json", "fields": [["x", "/a/-/b/-"]]}),
            vec![],
        ),
        (json!({"format": "json", "fields": [["x", "/a~2"]]}), vec![]),
        (
            json!({"format": "json", "fields": [["x", "/a"]], "bodies": [["/b/-", {"format": "json", "fields": [["y", "/y"]]}]]}),
            vec![],
        ),
        (
            json!({"format": "delimited", "delimiter": "\"", "fields": [["x", "0"]]}),
            vec![],
        ),
        (
            json!({"format": "delimited", "delimiter": ",", "fields": [["x", "01"]]}),
            vec![],
        ),
        (
            json!({"format": "kv", "pair": " ", "kv": " ", "fields": [["x", "a"]]}),
            vec![],
        ),
        (
            json!({"format": "kv", "pair": " ", "kv": "=", "fields": [["x", "a=b"]]}),
            vec![],
        ),
        (
            json!({"format": "kv", "pair": ",", "kv": "=", "fields": [["x", " a"]]}),
            vec![],
        ),
        (
            json!({"format": "kv", "pair": ",", "kv": "=", "fields": [["x", "a\t"]]}),
            vec![],
        ),
        (
            json!({"format": "kv", "pair": ",", "kv": "=", "fields": [["a", "a"], ["b", "b"], ["c", "c d"]]}),
            blanks_around_pairs(),
        ),
        (
            json!({"format": "kv", "pair": ",", "kv": "=", "value_end": "next_key", "fields": [["a", "a"], ["b", "b"], ["c", "c d"]]}),
            blanks_around_pairs(),
        ),
        (
            json!({"format": "kv", "pair": "\t", "kv": "=", "fields": [["a", "a"], ["b", "b"]]}),
            vec![
                "a=\tb=2".into(),
                " a =1 \t b= \"x\ty\" ".into(),
                "a=1\t \tb=2".into(),
            ],
        ),
        (
            json!({"format": "kv", "pair": ",", "kv": " ", "fields": [["a", "a"], ["b", "b"]]}),
            vec![
                "a 1,b 2".into(),
                "a 1,\tb \t\"2\"".into(),
                "a 1, b 2".into(),
            ],
        ),
        (
            json!({"format": "regex", "pattern": "(?P<a>x", "fields": [["x", "a"]]}),
            vec![],
        ),
        (
            json!({"format": "regex", "pattern": "(?P<a>x)", "fields": [["x", "b"]]}),
            vec![],
        ),
        (
            json!({"format": "json", "fields": [["x", "/a"], ["x", "/b"]]}),
            vec![],
        ),
        (
            json!({"format": "kv", "pair": " ", "kv": "=", "value_end": "next_key", "fields": [["a", "a"], ["b", "b"], ["c", "c"], ["a2", "a"]]}),
            [
                "a=one two b=2 c=three",
                "  a=one  two   b=2  ",
                "a=one two  \r\n",
                "a= b=2",
                "a=  ",
                "a= one b=2",
                "a=1 flag b=2",
                "flag a=1",
                "a=x = y =z b=2",
                "a=x=y z b=2",
                "a=see d=1 now b=2",
                "a=1 a=2 3",
                "a=\"one b=2\" flag b=3",
                "a=\"one\"two b=2",
                "a=the \"b\" b=2",
                "a=\"open b=2",
                "a=C:\\new dir b=2",
                "a=caf\u{e9} \u{1f600} \u{fc}=1 b=2",
                "a=1 =2 b=3",
                "=1 a=2",
                "a==1 b=2",
                "a",
                "",
            ]
            .map(String::from)
            .to_vec(),
        ),
        (
            json!({"format": "kv", "pair": ",", "kv": ":", "value_end": "next_key", "fields": [["a", "a"], ["b", "b"]]}),
            vec![
                "a:1,5,b:x,y".into(),
                ",,a:1,,2,b:3,,".into(),
                "a:12:30,b:1".into(),
            ],
        ),
        (
            json!({"format": "json", "value_end": "next_key", "fields": [["x", "/a"]]}),
            vec![],
        ),
        (
            json!({"format": "text", "fields": [["line", "text"], ["copy", "text"]], "none_values": ["-"]}),
            vec![
                "order A-1".into(),
                " \"order\u{e9}\" \r\n".into(),
                "a\nb\n\n".into(),
                "a\r".into(),
                "-\n".into(),
                "\u{feff}".into(),
                "".into(),
            ],
        ),
        (
            json!({"format": "text", "bodies": [["text", {"format": "json", "fields": [["id", "/id"]]}]]}),
            vec![r#"{"id":1}"#.into(), "x".into()],
        ),
        (json!({"format": "text", "fields": [["line", ""]]}), vec![]),
        (json!({"format": "text", "fields": [["line", "0"]]}), vec![]),
    ]
}

fn build(spec: &Value) -> Result<ParserSpec, String> {
    let text = |key: &str| spec[key].as_str().unwrap_or_default().to_owned();
    let char_of = |key: &str| text(key).chars().next().unwrap_or(' ');
    let format = match spec["format"].as_str() {
        Some("json") => Format::Json,
        Some("delimited") => Format::Delimited {
            delimiter: char_of("delimiter"),
        },
        Some("kv") => Format::Kv {
            pair_delimiter: char_of("pair"),
            key_value_delimiter: char_of("kv"),
        },
        Some("text") => Format::Text,
        Some("regex") => Format::Regex {
            pattern: text("pattern"),
        },
        other => panic!("format {other:?}"),
    };
    let mut builder = ParserSpec::builder(format);
    for field in spec["fields"].as_array().into_iter().flatten() {
        builder = builder.field(
            field[0].as_str().unwrap_or_default(),
            field[1].as_str().unwrap_or_default(),
        );
    }
    for body in spec["bodies"].as_array().into_iter().flatten() {
        builder = builder.body(body[0].as_str().unwrap_or_default(), build(&body[1])?);
    }
    if spec["empty_as_none"].as_bool() == Some(true) {
        builder = builder.empty_as_none();
    }
    if let Some(values) = spec["none_values"].as_array() {
        builder = builder.none_values(values.iter().filter_map(Value::as_str));
    }
    if spec["value_end"] == "next_key" {
        builder = builder.value_end(ValueEnd::NextKey);
    }
    builder.build().map_err(|err| err.to_string())
}

fn names(spec: &Value, out: &mut Vec<String>) {
    for field in spec["fields"].as_array().into_iter().flatten() {
        out.push(field[0].as_str().unwrap_or_default().to_owned());
    }
    for body in spec["bodies"].as_array().into_iter().flatten() {
        names(&body[1], out);
    }
}

fn describe(record: &FieldRecord<'_>, names: &[String]) -> String {
    let texts: Vec<Value> = record.iter().map(|(n, v)| json!([n, v])).collect();
    let lists: Vec<Value> = names
        .iter()
        .filter_map(|name| record.get_list(name).map(|items| json!([name, items])))
        .collect();
    json!({"texts": texts, "lists": lists}).to_string()
}

pub(crate) fn write() {
    for (spec, records) in cases() {
        let built = build(&spec);
        println!("S\t{spec}\t{}", if built.is_ok() { "ok" } else { "error" });
        let Ok(parser) = built else { continue };
        let mut declared = Vec::new();
        names(&spec, &mut declared);
        for raw in records {
            let result = match parser.parse(&raw) {
                Ok(record) => describe(&record, &declared),
                Err(_) => "malformed".to_owned(),
            };
            println!("R\t{}\t{result}", json(&raw));
        }
    }
}

fn blanks_around_pairs() -> Vec<String> {
    [
        "a=1, b=2",
        "a=1,\tb=2",
        " \ta=1,b=2",
        "a =1,b\t=2",
        "a = 1 , b = 2 ",
        "a=\"x, y\", b=\"z\"",
        "a= \"x, y\", b=2",
        "a=\"x\" , b=2",
        "a \t= \"x\" ",
        "a=1, c d = 3, b=2",
        "a=1, c d , b=2",
        "a , b=2",
        "a=1, ",
        "a=1, , b=2",
        "a=1, =2",
        "a=1,=2",
        "a=\"x\" y, b=2",
        "a= \"x\" y, b=2",
        "a= \"x, b=2",
        "a=x \"y\", b=2",
        "a=\u{a0}1,\u{a0}b=2",
        " \t",
    ]
    .map(String::from)
    .to_vec()
}
