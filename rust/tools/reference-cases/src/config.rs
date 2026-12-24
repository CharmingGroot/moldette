//! How configurations are read and built. `B` lines give a base text: its id,
//! `yaml` or `json`, and the text as JSON. `C` lines give the id of a base, a
//! change to its lines and the outcome as JSON: the load or build error with
//! its key path and position, or the digest, the report and the lineage.
//! Syntax errors are compared by kind only, as the readers word and place
//! them differently.
//!
//! Changes work on the lines of the text split at `\n`: `-` keeps the text,
//! `del:N` removes line `N`, `dup:N` repeats it, `ind:N` indents it by one
//! space, and `val:N:V` replaces what follows the first `: ` (or a final
//! `:`, or a leading `- `) with `V`.

use std::borrow::Cow;
use std::fs;
use std::ops::Range;
use std::path::Path;
use std::sync::Arc;

use moldette_config::{
    Arguments, Config, LineageCondition, LineagePath, LineageRead, LineageSource, LoadError,
    LoadErrorKind, Registry, Severity, Specs, TestEntry,
};
use moldette_core::{Malformed, SpecError};
use moldette_mapper::Op;
use moldette_parser::Parser;

use crate::json;

const VARIANTS: [&str; 20] = [
    "",
    "~",
    "[]",
    "{}",
    "x",
    "'01'",
    "01",
    "-1",
    "1.5",
    "4294967296",
    "true",
    "&a x",
    "!!str x",
    "*a",
    "[x, {y: z}]",
    "{x: [y]}",
    "\"\\u00e9\\t\"",
    "'a''b' # note",
    "|",
    ">-",
];

pub(crate) fn write() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..");
    for (id, (format, text, mutate)) in bases(&root).into_iter().enumerate() {
        println!("B\t{id}\t{format}\t{}", json(&text));
        println!("C\t{id}\t-\t{}", json(&outcome(format, &text)));
        if mutate {
            for change in changes(&text) {
                let changed = apply(&text, &change);
                println!("C\t{id}\t{change}\t{}", json(&outcome(format, &changed)));
            }
        }
    }
}

fn bases(root: &Path) -> Vec<(&'static str, String, bool)> {
    let read = |path: &str| fs::read_to_string(root.join(path)).expect("file is read");
    let mut bases = Vec::new();
    for path in [
        "rust/crates/moldette-config/tests/fixtures/nginx_access.yaml",
        "rust/crates/moldette-config/tests/fixtures/order_api.yaml",
        "rust/crates/moldette-config/tests/fixtures/order_bodies.yaml",
        "rust/crates/moldette-config/tests/fixtures/order_export.yaml",
        "examples/configs/access-log/config.yaml",
        "examples/configs/csv-export/config.yaml",
        "examples/configs/json-api/config.yaml",
        "examples/configs/syslog/config.yaml",
    ] {
        bases.push(("yaml", read(path), true));
    }
    for text in [
        FIXED_ORDERS,
        DEPRECATED_FIELDS,
        NO_RULES,
        LISTS,
        TEMPLATES,
        CONDITIONS,
    ] {
        bases.push(("yaml", text.to_owned(), true));
    }
    bases.push((
        "yaml",
        CONDITIONS.replacen("exists: true", "equals: gift", 1),
        false,
    ));
    for (from, to) in [
        ("{region}-{number}", "{region"),
        ("{region}-{number}", "{region}-{zone}"),
        ("{region}-{number}", "{region}-{skus}"),
        ("{{{region}}}", "{{region}"),
    ] {
        bases.push(("yaml", TEMPLATES.replacen(from, to, 1), false));
    }
    bases.push((
        "json",
        read("rust/crates/moldette-config/tests/fixtures/nginx_access.json"),
        false,
    ));
    let mut directories: Vec<_> = fs::read_dir(root.join("specification/conformance"))
        .expect("conformance cases")
        .map(|entry| entry.expect("entry").path())
        .filter(|path| path.is_dir())
        .collect();
    directories.sort();
    for directory in directories {
        for (name, format) in [("config.yaml", "yaml"), ("config.json", "json")] {
            if let Ok(text) = fs::read_to_string(directory.join(name)) {
                bases.push((format, text, false));
            }
        }
    }
    for path in ["docs/CONFIGURATION.md", "README.md"] {
        for (info, text) in blocks(&read(path)) {
            match info.as_str() {
                "yaml" => bases.push(("yaml", text, false)),
                "json config" => bases.push(("json", text, false)),
                _ => {}
            }
        }
    }
    bases.extend(YAML.iter().map(|text| ("yaml", (*text).to_owned(), false)));
    bases.push(("yaml", deep("parser: {format: x, a: ", 127, "}"), false));
    bases.push(("yaml", deep("parser: {format: x, a: ", 128, "}"), false));
    bases.extend(JSON.iter().map(|text| ("json", (*text).to_owned(), false)));
    for depth in [125, 126, 127, 128] {
        bases.push((
            "json",
            deep(r#"{"parser": {"format": "x", "a": "#, depth, "}}"),
            false,
        ));
    }
    bases.push(("yaml", TWO_DIGIT_YEARS.to_owned(), false));
    bases.push((
        "yaml",
        read("examples/configs/payment-events/config.yaml"),
        false,
    ));
    bases.push(("yaml", NESTED_CONDITIONS.to_owned(), true));
    for items in EMPTY_ITEMS {
        bases.push((
            "yaml",
            format!("mapper:\n  schema: {{name: a, version: 1}}\n  rules:\n{items}"),
            false,
        ));
    }
    bases.push(("yaml", CLASSIFIERS.to_owned(), true));
    for (from, to) in [
        ("message: /message", "message: /message, code: /code"),
        ("message: /message", "message: /message/-"),
        ("[message, note]", "[message, text]"),
        ("{region}/{zone}", "{region"),
        ("{region}/{zone}", "{region}/{tags}"),
        ("field: zone", "field: code"),
        ("exists: true", "equals: a"),
        ("fields: [owner]", "fields: [owner, team]"),
        ("fields: [owner]", "fields: [owner, code]"),
        ("- {pattern: '^east/', values", "- {values"),
        ("'^east/'", "'east('"),
        ("- trim\n", "- split: {separator: ' '}\n"),
    ] {
        bases.push(("yaml", CLASSIFIERS.replacen(from, to, 1), false));
    }
    bases.push(("yaml", HIDDEN_RULES.to_owned(), false));
    for (from, to) in [
        ("'order|', when", "'', when"),
        ("'login|'", "'^.*$'"),
        ("'login|'", "'login|^'"),
        ("'login|', values", "'login|', when: {}, values"),
        (
            "{pattern: 'disk', values: {code: J}}",
            "{when: {field: service, exists: true}, values: {code: J}}",
        ),
        ("(?i)disk", ".*"),
        ("exists: false", "gt: 1"),
        ("equals: cart", "via: [trim], equals: payment"),
        ("when: {field: service, equals: cart}, ", ""),
    ] {
        bases.push(("yaml", HIDDEN_RULES.replacen(from, to, 1), false));
    }
    for pattern in [
        r"(?:a|b)=(\d+)",
        r"(a|b)=(\d+)",
        r"a=\d+",
        r"(\d+)(?=;)",
        r"(a)=(\d+)(?=;)",
    ] {
        for steps in ["", "limits: {backtrack_steps: 1000}\n"] {
            let config = EXTRACT.replacen("PATTERN", pattern, 1) + steps;
            bases.push(("yaml", config, false));
        }
    }
    for argument in [
        "time_zone: Asia/Seoul",
        "time_zone: Etc/UTC",
        "offset: '+09:00'",
        "offset: '+00:00'",
        "year: 2026",
    ] {
        let config = UTC_NAMES.replacen("time_zone: Asia/Seoul", argument, 1);
        bases.push(("yaml", config, false));
    }
    for value_end in ["next_key", "pair_delimiter", "Next_key", "' '"] {
        let config = ORDER_TEXT.replacen("next_key", value_end, 1);
        bases.push(("yaml", config, false));
    }
    bases.push((
        "yaml",
        "parser: {format: json, fields: {id: /id}, value_end: next_key}\n".to_owned(),
        false,
    ));
    bases.push(("yaml", CANDIDATES.to_owned(), true));
    for (from, to) in [
        ("{day}T{time}Z", "{day"),
        ("{day}T{time}Z", "{day}T{hour}Z"),
        ("{day}T{time}Z", "{day}T{skus}Z"),
        ("(\\S+)'}}]}", "\\S+'}}]}"),
        (
            "- from: skus",
            "- {from: skus, via: [{split: {separator: ' '}}]}",
        ),
        ("- from: skus", "- coalesce: [skus]"),
        ("- from: skus", "- {}"),
        ("- from: skus", "- skus"),
        ("default: '2026-01-01T00:00:00Z'", "fallback: note"),
        ("[day]/[month]/[year]", "[day]/[month]/[year repr:last_two]"),
    ] {
        bases.push(("yaml", CANDIDATES.replacen(from, to, 1), false));
    }
    bases.push((
        "yaml",
        "schemas: [{name: a, version: 1, fields: [{name: b, type: string}]}]\nmapper: {schema: {name: a, version: 1}, rules: [{target: b, candidates: []}]}\n".to_owned(),
        false,
    ));
    for size in [
        "regex_size_kib: 1",
        "regex_size_kib: 0",
        "regex_size_kib: 4294967295",
        "regex_size_kib: 4294967296",
        "regex_size_mib: 1, regex_size_kib: 1024",
        "regex_size_kib: 1024, regex_size_mib: 1",
    ] {
        let config = EXTRACT.replacen("PATTERN", "a=([0-9])", 1);
        bases.push(("yaml", format!("{config}limits: {{{size}}}\n"), false));
    }
    for parser in [
        "{format: text, fields: {note: text}}",
        "{format: text, fields: {note: /text}}",
        "{format: text, fields: {note: text}, ignored: [text]}",
        "{format: text, fields: {note: text}, pattern: a}",
        "{format: json, fields: {id: /id}, bodies: [{path: /note, format: text, fields: {note: text}}]}",
        "{format: json, bodies: [{path: /note, format: text, fields: {note: note}}]}",
    ] {
        let config = EXTRACT
            .replacen("{format: json, fields: {note: /note}}", parser, 1)
            .replacen("PATTERN", "a=([0-9])", 1);
        bases.push(("yaml", config, false));
    }
    bases.push(("yaml", EXPRESSIONS.to_owned(), true));
    for (from, to) in [
        ("float(price) * float(quantity)", "price * quantity"),
        (
            "float(price) * float(quantity)",
            "float(price) * float(count)",
        ),
        (
            "float(price) * float(quantity)",
            "float(price) * float(region)",
        ),
        ("float(price) * float(quantity)", "float(skus)"),
        ("float(price) * float(quantity)", "string(float(price))"),
        ("float(price) * float(quantity)", "float(price"),
        ("float(price) * float(quantity)", "total(price)"),
        ("float(price) * float(quantity)", "price ?? list_price"),
        (
            "float(price) * float(quantity)",
            "price ?? float(list_price)",
        ),
        (
            "float(price) * float(quantity)",
            "empty_as_none(price) ?? list_price ?? \"0\"",
        ),
        (
            "float(price) * float(quantity)",
            "empty_as_none(price) ?? list_price",
        ),
        (
            "float(price) * float(quantity)",
            "extract(price, \"([0-9]+\")",
        ),
        (
            "float(price) * float(quantity)",
            "extract(price, \"[0-9]+\")",
        ),
        ("expr: price ?? list_price", "expr: bool(price)"),
        (
            "[year]-[month]-[day]T[hour]:[minute]:[second]",
            "[month]/[day]/[year repr:last_two]",
        ),
        (
            "timestamp(day, formats=[\"[year]-[month]-[day]T[hour]:[minute]:[second]\"])",
            "timestamp(day, formats=[\"[year]-[month]-[day]T[hour]:[minute]Z\"], offset=\"+09:00\")",
        ),
        (
            "timestamp(day, formats=[\"[year]-[month]-[day]T[hour]:[minute]:[second]\"])",
            "timestamp(day, formats=[\"[year]-[month]-[day]T[hour]:[minute]Z\"], offset=\"+00:00\")",
        ),
        ("exists(skus) && ", "skus == \"a\" && "),
        ("int(quantity) > 0", "int(quantity)"),
        ("int(quantity) > 0", "int(quantity) >"),
        ("int(quantity) > 0", "int(code) > 0"),
        ("region in [\"eu\", \"us\"]", "region in []"),
        ("region in [\"eu\", \"us\"]", "team == \"a\""),
        ("region in [\"eu\", \"us\"]", "skus == \"a\""),
        ("region in [\"eu\", \"us\"]", "exists(skus)"),
        ("region == \"kr\"", "region in [\"eu\", \"us\"]"),
        ("- from: skus", "- expr: skus"),
        ("{target: skus, from: skus}", "{target: skus, expr: skus}"),
        (
            "{target: skus, from: skus}",
            "{target: skus, candidates: [{expr: id}]}",
        ),
        (
            "{target: skus, from: skus}",
            "{target: skus, expr: id, via: [trim]}",
        ),
        (
            "{target: skus, from: skus}",
            "{target: skus, expr: id, fallback: id}",
        ),
        (
            "{target: skus, from: skus}",
            "{target: skus, expr: id, from: id}",
        ),
        ("- from: region", "- expr: region"),
        ("default: 0", "default: none"),
    ] {
        bases.push(("yaml", EXPRESSIONS.replacen(from, to, 1), false));
    }
    bases
}

fn deep(prefix: &str, depth: usize, suffix: &str) -> String {
    format!(
        "{prefix}{}1{}{suffix}",
        "[".repeat(depth),
        "]".repeat(depth)
    )
}

fn blocks(document: &str) -> Vec<(String, String)> {
    let mut blocks = Vec::new();
    let mut open: Option<(String, String)> = None;
    for line in document.lines() {
        match (open.take(), line.strip_prefix("```")) {
            (None, Some(info)) => open = Some((info.to_owned(), String::new())),
            (Some(block), Some("")) => blocks.push(block),
            (Some((info, mut text)), _) => {
                text.push_str(line);
                text.push('\n');
                open = Some((info, text));
            }
            (None, None) => {}
        }
    }
    blocks
}

fn changes(text: &str) -> Vec<String> {
    let mut changes = Vec::new();
    for (n, line) in text.split('\n').enumerate() {
        if line.trim().is_empty() {
            continue;
        }
        changes.push(format!("del:{n}"));
        changes.push(format!("dup:{n}"));
        changes.push(format!("ind:{n}"));
        if value_start(line).is_some() {
            changes.extend(VARIANTS.iter().map(|variant| format!("val:{n}:{variant}")));
        }
    }
    changes
}

fn value_start(line: &str) -> Option<usize> {
    if let Some(i) = line.find(": ") {
        return Some(i + 2);
    }
    if line.ends_with(':') {
        return Some(line.len());
    }
    let trimmed = line.trim_start();
    trimmed
        .starts_with("- ")
        .then(|| line.len() - trimmed.len() + 2)
}

fn apply(text: &str, change: &str) -> String {
    let mut lines: Vec<String> = text.split('\n').map(str::to_owned).collect();
    let mut parts = change.splitn(3, ':');
    let op = parts.next().expect("op");
    let n: usize = parts.next().expect("line").parse().expect("line number");
    match op {
        "del" => {
            lines.remove(n);
        }
        "dup" => lines.insert(n, lines[n].clone()),
        "ind" => lines[n].insert(0, ' '),
        _ => {
            let start = value_start(&lines[n]).expect("value");
            let mut line = lines[n][..start].to_owned();
            if start == lines[n].len() && lines[n].ends_with(':') {
                line.push(' ');
            }
            line.push_str(parts.next().expect("variant"));
            lines[n] = line;
        }
    }
    lines.join("\n")
}

fn outcome(format: &str, text: &str) -> String {
    let config = if format == "yaml" {
        Config::from_yaml(text)
    } else {
        Config::from_json(text)
    };
    let config = match config {
        Ok(config) => config,
        Err(err) => return format!("load {}", error(&err)),
    };
    match config.build(&registry()) {
        Ok(specs) => built(&specs),
        Err(err) => format!("build {}", error(&err)),
    }
}

fn error(err: &LoadError) -> String {
    match err.kind() {
        LoadErrorKind::Syntax(_) => "syntax".to_owned(),
        _ => err.to_string(),
    }
}

fn built(specs: &Specs) -> String {
    let mut out = format!("ok {}", specs.digest());
    for diagnostic in specs.report().diagnostics() {
        let severity = match diagnostic.severity() {
            Severity::Error => "error",
            _ => "warning",
        };
        out.push_str(&format!("\n{severity} {diagnostic}"));
    }
    if let Some(lineage) = specs.lineage() {
        out.push_str(&format!(
            "\nlineage {} {}",
            lineage.schema(),
            lineage.version()
        ));
        for classifier in lineage.classifiers() {
            out.push_str(&format!(
                "\nclassifier {} {} ops=[{}]",
                classifier.fields().join(","),
                source(classifier.source()),
                classifier.ops().join(",")
            ));
            classifier
                .reads()
                .iter()
                .for_each(|entry| read(&mut out, "read", entry));
            classifier
                .tested()
                .iter()
                .for_each(|entry| read(&mut out, "tested", entry));
        }
        for field in lineage.fields() {
            out.push_str(&format!(
                "\nfield {} {} ops=[{}] default={}",
                field.name(),
                source(field.source()),
                field.ops().join(","),
                field.default().unwrap_or("-")
            ));
            field
                .reads()
                .iter()
                .for_each(|entry| read(&mut out, "read", entry));
            if let Some(when) = field.when() {
                out.push_str(&format!("\n  when {}", condition(when)));
            }
        }
    }
    out
}

fn source(entry: &LineageSource) -> String {
    match entry {
        LineageSource::From => "from".to_owned(),
        LineageSource::Coalesce => "coalesce".to_owned(),
        LineageSource::Constant(value) => format!("constant:{value}"),
        LineageSource::Template(template) => format!("template:{template}"),
        LineageSource::Candidates(candidates) => {
            let candidates: Vec<String> = candidates
                .iter()
                .map(|candidate| {
                    let reads: Vec<_> = candidate.reads().iter().map(LineageRead::field).collect();
                    format!(
                        "{} reads=[{}] ops=[{}]",
                        source(candidate.source()),
                        reads.join(","),
                        candidate.ops().join(",")
                    )
                })
                .collect();
            format!("candidates({})", candidates.join("; "))
        }
        LineageSource::Expression(text) => format!("expr:{text}"),
        LineageSource::SameName => "same_name".to_owned(),
        _ => "absent".to_owned(),
    }
}

fn read(out: &mut String, label: &str, read: &LineageRead) {
    out.push_str(&format!(
        "\n  {label} {} fallback={} origin={}{}",
        read.field(),
        read.is_fallback(),
        origin(read.origin()),
        classified(read.classifier())
    ));
}

fn classified(classifier: Option<usize>) -> String {
    classifier.map_or_else(String::new, |i| format!(" classifier={i}"))
}

fn condition(entry: &LineageCondition) -> String {
    let list = |conditions: &[LineageCondition]| {
        let conditions: Vec<String> = conditions.iter().map(condition).collect();
        conditions.join("; ")
    };
    let tested = match entry {
        LineageCondition::Test(tested) => tested,
        LineageCondition::All(conditions) => return format!("all({})", list(conditions)),
        LineageCondition::Any(conditions) => return format!("any({})", list(conditions)),
        LineageCondition::Expression(expression) => {
            let reads = expression.reads().iter().map(LineageRead::field);
            let reads = reads.collect::<Vec<_>>().join(",");
            return format!("expr:{} reads=[{reads}]", expression.text());
        }
        _ => return "unknown".to_owned(),
    };
    let test = match tested.test() {
        TestEntry::Equals(text) => format!("equals:{text}"),
        TestEntry::In(texts) => format!("in:[{}]", texts.join(",")),
        TestEntry::Matches(pattern) => format!("matches:{pattern}"),
        TestEntry::Exists(expected) => format!("exists:{expected}"),
        TestEntry::Compare { comparison, number } => format!("{}:{number}", comparison.key()),
        _ => "unknown".to_owned(),
    };
    let ops = tested.ops().join(",");
    format!(
        "{} ops=[{ops}] {test} origin={}{}",
        tested.field(),
        origin(tested.origin()),
        classified(tested.classifier())
    )
}

fn origin(paths: &[LineagePath]) -> String {
    let paths: Vec<String> = paths
        .iter()
        .map(|path| format!("{}:{}", path.format(), path.path()))
        .collect();
    paths.join(">")
}

const FIXED_ORDERS: &str = r#"
schemas:
  - name: order
    version: 1
    fields:
      - {name: order_id, type: string, required: true}
      - {name: status, type: string}
      - {name: amount, type: float}
parser:
  format: fixed_width
  padding: "."
  widths: [6, 8, 8]
  fields: {order_id: "0", status: "1", amount: "2"}
mapper:
  schema: {name: order, version: 1}
  rules:
    - target: order_id
      from: order_id
      via:
        - pad: {width: 8, fill: "0"}
    - target: status
      from: status
      via:
        - relabel: {pairs: {paid: settled, open: pending}}
        - upper
resp:
  schema: {name: order, version: 1}
"#;

const DEPRECATED_FIELDS: &str = r#"schemas:
  - name: order
    version: 1
    fields:
      - {name: id, type: string, required: true}
      - {name: coupon, type: string, required: true, deprecated: true}
      - {name: note, type: string, deprecated: true}
      - {name: channel, type: string, deprecated: true}
      - {name: amount, type: float}
parser:
  format: kv
  pair_delimiter: " "
  key_value_delimiter: "="
  fields: {id: id, note: note, total: total}
mapper:
  schema: {name: order, version: 1}
  rules:
    - {target: amount, from: total}
    - {target: channel, constant: web}
resp:
  schema: {name: order, version: 1}
"#;

const NO_RULES: &str = r#"schemas:
  - name: order
    version: 1
    fields:
      - {name: id, type: string, required: true}
      - {name: note, type: string}
      - {name: amount, type: float}
parser:
  format: kv
  pair_delimiter: " "
  key_value_delimiter: "="
  fields: {amount: amount}
mapper:
  schema: {name: order, version: 1}
"#;

const LISTS: &str = r#"schemas:
  - name: order
    version: 1
    fields:
      - {name: id, type: string, required: true}
      - {name: skus, type: string, list: true, max_items: 4}
      - {name: tags, type: string, list: true}
      - {name: first_sku, type: string}
      - {name: placed_at, type: timestamp}
      - {name: tier, type: string}
parser:
  format: json
  fields: {id: /id, skus: /items/-/sku, tags: /tags, time: /time, total: /total}
  none_values: ["-", ""]
  empty_as_none: true
mapper:
  schema: {name: order, version: 1}
  explicit_rules: false
  rules:
    - {target: tags, from: tags, via: [{split: {separator: ","}}, trim]}
    - {target: first_sku, coalesce: [skus, id], fallback: id, default: none}
    - target: placed_at
      from: time
      via:
        - timestamp: {formats: ["[month repr:short] [day]"], year: 2024, offset: "+09:00"}
    - target: tier
      from: total
      via:
        - classify: {rules: [{pattern: '^\d{4,}', value: gold}], default: basic}
        - lookup: {table: {gold: G, basic: B}, keep_unmatched: true}
resp:
  schema: {name: order, version: 1}
  strict: true
"#;

const TEMPLATES: &str = r#"schemas:
  - name: order
    version: 1
    fields:
      - {name: id, type: string, required: true}
      - {name: placed_at, type: timestamp}
      - {name: label, type: string}
parser:
  format: json
  fields: {region: /region, number: /number, date: /date, time: /time, skus: /items/-/sku}
mapper:
  schema: {name: order, version: 1}
  rules:
    - {target: id, template: "{region}-{number}", default: none}
    - {target: placed_at, template: "{date}T{time}Z", fallback: date}
    - {target: label, template: "{{{region}}}", via: [trim]}
resp:
  schema: {name: order, version: 1}
"#;

const CANDIDATES: &str = r#"schemas:
  - name: order
    version: 1
    fields:
      - {name: ordered_at, type: timestamp}
      - {name: skus, type: string, list: true}
parser:
  format: json
  fields: {note: /note, day: /day, time: /time, skus: /items/-/sku}
mapper:
  schema: {name: order, version: 1}
  rules:
    - target: ordered_at
      candidates:
        - {from: note, via: [{extract: {pattern: 'at=(\S+)'}}]}
        - from: note
          via:
            - extract: {pattern: 'on (\S+)'}
            - timestamp: {formats: ["[day]/[month]/[year]"]}
        - template: "{day}T{time}Z"
      via: [trim]
      default: '2026-01-01T00:00:00Z'
    - target: skus
      when: {field: note, exists: true}
      candidates:
        - from: skus
        - {from: note, via: [{split: {separator: ","}}]}
resp:
  schema: {name: order, version: 1}
"#;

const CONDITIONS: &str = r#"schemas:
  - name: payment
    version: 1
    fields:
      - {name: id, type: string, required: true}
      - {name: amount, type: float}
      - {name: retry_after, type: int}
      - {name: tagged, type: bool}
parser:
  format: json
  fields:
    id: /id
    type: /type
    status: /status
    refunded: /refund/amount
    charged: /charge/amount
    retry: /retry_after
    tags: /tags/-
mapper:
  schema: {name: payment, version: 1}
  rules:
    - target: amount
      from: refunded
      when:
        field: type
        equals: refund
    - target: amount
      from: charged
      when:
        field: type
        in: [charge, capture]
    - target: amount
      constant: "0"
    - target: retry_after
      from: retry
      when:
        field: status
        matches: "^5"
    - target: tagged
      constant: "true"
      when:
        field: tags
        exists: true
resp:
  schema: {name: payment, version: 1}
"#;

/// Empty items of a block sequence, whose position is after the next `-`.
const EMPTY_ITEMS: [&str; 9] = [
    "    -\n    - x\n",
    "    - \n    -   {target: x}\n",
    "    - # a\n    - # b\n      x\n",
    "    -\n    -\n",
    "    -\n    -\t x\n",
    "    -\n    - - x\n",
    "    -\n\n    # a\n    - x\n",
    "    - target: x\n      via:\n        -\n    - x\n",
    "    - target: x\n      from: x\n      via:\n      -\n      - trim\n",
];

const NESTED_CONDITIONS: &str = r#"schemas:
  - name: usage
    version: 1
    fields:
      - {name: host, type: string}
      - {name: level, type: string}
parser:
  format: json
  fields: {host: /host, region: /region, load: /load, note: /note}
mapper:
  schema: {name: usage, version: 1}
  rules:
    - target: level
      constant: high
      when:
        all:
          - field: region
            in: [east, west]
          - any:
              - field: load
                gte: 90
              - field: note
                via:
                  - trim
                  - extract: {pattern: 'cpu ([0-9.]+)%'}
                gt: 89.5
              - {field: note, exists: false}
    - target: level
      constant: low
      when: {field: load, lt: 1e1}
    - target: level
      constant: normal
      when:
        any:
          - {field: load, lte: +50}
          - {field: note, via: [lowercase], equals: idle}
resp:
  schema: {name: usage, version: 1}
"#;

const CLASSIFIERS: &str = r#"schemas:
  - name: event
    version: 1
    fields:
      - {name: id, type: string}
      - {name: code, type: string}
      - {name: level, type: int}
      - {name: title, type: string}
parser:
  format: json
  fields: {id: /id, message: /message, note: /note, region: /region, zone: /zone, tags: /tags/-}
mapper:
  schema: {name: event, version: 1}
  classifiers:
    - coalesce: [message, note]
      via:
        - trim
      fields:
        - code
        - severity
      rules:
        - pattern: "disk full"
          values: {code: E-101, severity: high}
        - pattern: "time ?out"
          when:
            field: zone
            in: [a, b]
          values:
            code: E-201
        - when: {field: tags, exists: true}
          values: {}
      default:
        code: NONE
    - template: "{region}/{zone}"
      fields: [owner]
      rules:
        - {pattern: '^east/', values: {owner: ops}}
  rules:
    - target: level
      from: severity
      via:
        - lookup: {table: {high: "3"}}
    - target: title
      template: "{code} {owner}"
      when: {field: code, matches: "^E"}
    - {target: title, from: message}
resp:
  schema: {name: event, version: 1}
"#;

const ORDER_TEXT: &str = r#"schemas:
  - {name: order, version: 1, fields: [{name: id, type: string}, {name: buyer, type: string}]}
parser:
  format: json
  bodies:
    - path: /text
      format: kv
      pair_delimiter: " "
      key_value_delimiter: "="
      value_end: next_key
      fields: {id: id, buyer: buyer}
mapper: {schema: {name: order, version: 1}}
resp: {schema: {name: order, version: 1}}
"#;

const EXTRACT: &str = r#"schemas:
  - {name: order, version: 1, fields: [{name: quantity, type: int}]}
parser: {format: json, fields: {note: /note}}
mapper:
  schema: {name: order, version: 1}
  rules:
    - target: quantity
      from: note
      via: [trim, {extract: {pattern: 'PATTERN'}}]
"#;

const EXPRESSIONS: &str = r#"schemas:
  - name: order
    version: 1
    fields:
      - {name: id, type: string, required: true}
      - {name: total, type: float}
      - {name: price, type: string}
      - {name: placed_at, type: timestamp}
      - {name: skus, type: string, list: true}
      - {name: team, type: string}
parser:
  format: json
  fields:
    id: /id
    price: /price
    list_price: /list_price
    quantity: /quantity
    day: /day
    region: /region
    skus: /items/-/sku
mapper:
  schema: {name: order, version: 1}
  classifiers:
    - from: region
      fields: [team]
      rules:
        - when: region in ["eu", "us"]
          values: {team: west}
        - when: region == "kr"
          values: {team: east}
  rules:
    - {target: id, from: id}
    - target: total
      expr: float(price) * float(quantity)
      when:
        any:
          - int(quantity) > 0
          - exists(skus) && team == "west"
      default: 0
    - target: price
      expr: price ?? list_price
    - target: placed_at
      expr: 'timestamp(day, formats=["[year]-[month]-[day]T[hour]:[minute]:[second]"])'
    - {target: skus, from: skus}
    - {target: team, from: team}
resp:
  schema: {name: order, version: 1}
"#;

const HIDDEN_RULES: &str = r#"schemas:
  - name: event
    version: 1
    fields:
      - {name: code, type: string}
      - {name: kind, type: string}
parser:
  format: json
  fields: {message: /m, service: /s}
mapper:
  schema: {name: event, version: 1}
  classifiers:
    - from: message
      fields: [code]
      rules:
        - {pattern: 'timeout', when: {field: service, equals: payment}, values: {code: A}}
        - {pattern: 'timeout', when: {field: service, equals: cart}, values: {code: B}}
        - {pattern: 'timeout', when: {field: service, equals: payment}, values: {code: C}}
        - {pattern: 'queue', values: {code: D}}
        - {pattern: 'queue', when: {field: service, equals: cart}, values: {code: E}}
        - {when: {field: service, exists: false}, values: {code: F}}
        - {when: {field: service, exists: false}, values: {code: G}}
        - {pattern: 'order|', when: {field: service, equals: order}, values: {code: H}}
        - {pattern: 'login|', values: {code: I}}
        - {pattern: 'disk', values: {code: J}}
        - {pattern: 'disk', values: {code: K}}
  rules:
    - target: kind
      from: message
      via:
        - trim
        - classify:
            rules:
              - {pattern: 'disk', value: disk}
              - {pattern: '(?i)disk', value: disk}
              - {pattern: 'disk', value: storage}
              - {pattern: '.*', value: other}
"#;

const UTC_NAMES: &str = r#"schemas:
  - {name: order, version: 1, fields: [{name: placed_at, type: timestamp}]}
parser: {format: json, fields: {placed: /placed}}
mapper:
  schema: {name: order, version: 1}
  rules:
    - target: placed_at
      from: placed
      via:
        - timestamp:
            formats:
              - "[year]-[month]-[day]T[hour]:[minute]:[second]"
              - "[year]-[month]-[day]T[hour]:[minute]:[second]Z"
              - "[year]-[month]-[day]T[hour]:[minute]:[second][first [[offset_hour sign:mandatory]] [ UTC]]"
            time_zone: Asia/Seoul
resp:
  schema: {name: order, version: 1}
"#;

const TWO_DIGIT_YEARS: &str = r#"schemas:
  - name: order
    version: 1
    fields:
      - {name: id, type: string, required: true}
      - {name: placed_at, type: timestamp}
      - {name: shipped_at, type: timestamp}
      - {name: week, type: timestamp}
parser:
  format: delimited
  delimiter: ";"
  fields: {id: "0", placed: "1", shipped: "2", week: "3"}
mapper:
  schema: {name: order, version: 1}
  rules:
    - target: placed_at
      from: placed
      via:
        - trim
        - timestamp:
            year: 1999
            formats:
              - "[day].[month].[year]"
              - "[day].[month].[year repr:last_two]"
    - target: shipped_at
      from: shipped
      via:
        - timestamp:
            formats:
              - "[day].[month].[year repr:century][year repr:last_two]"
              - "[first [[year]-[month]-[day]] [[year repr:last_two]-[month]-[day]]]"
    - target: week
      from: week
      via:
        - timestamp:
            formats:
              - "[year base:iso_week]-W[week_number]-[weekday repr:monday]"
              - "[year base:iso_week repr:last_two]-W[week_number]-[weekday repr:monday]"
resp:
  schema: {name: order, version: 1}
"#;

const YAML: [&str; 104] = [
    "schemas: &a [x, {y\n",
    "schemas: !!seq [x, y\n  z: 1\n",
    "schemas: &a [x]\nparser: {format: json}\n",
    "schemas: &a [x] # c\nparser: [\n",
    "parser: {format: x, a: &b [1, 2}\n",
    "parser: {format: x, a: &b [1, 2]}\n",
    "parser: {format: x, a: !!seq [1, {b: c]}\n",
    "parser: {format: x, a: [&b 1, 2}\n",
    "parser: !!map {format: x\n",
    "parser: {format: json, none_values: [-, '']}\n",
    "parser: {format: json, none_values: [- a]}\n",
    "parser: {format: json, fields: {a: /a}, ignored: [/b, /c/-/d]}\n",
    "parser: {format: json, empty_as_none: true, none_values: [x], ignored: [/b]}\n",
    "parser: {format: json, bodies: [{path: /a, format: json, ignored: [/b, c]}]}\n",
    "parser: {format: json, fields: {a: /a}, ignored: [/a/-/-]}\n",
    "parser: {format: json, ignored: /b}\n",
    "parser: {format: kv, pair_delimiter: ' ', key_value_delimiter: '=', ignored: [a, b=c]}\n",
    "parser: {format: kv, pair_delimiter: ' ', key_value_delimiter: '=', ignored: [a]}\n",
    "parser: {format: delimited, delimiter: ',', ignored: ['1']}\n",
    "parser: {format: regex, pattern: a, ignored: [b]}\n",
    "parser: {format: json, fields: {a: a}}\n",
    "parser: {format: delimited, delimiter: ',', fields: {a: a}}\n",
    "parser: {format: regex, pattern: '(?P<a>.)', fields: {a: b}}\n",
    "parser: {format: delimited, delimiter: ',', columns: [a, b], header: true, fields: {x: b}}\n",
    "parser: {format: delimited, delimiter: ',', columns: [a, b], none_values: [x], fields: {x: a}}\n",
    "parser: {format: delimited, delimiter: ',', header: true, fields: {x: '1'}}\n",
    "parser: {format: delimited, delimiter: ',', columns: [a, b], fields: {x: '1'}}\n",
    "parser: {format: delimited, delimiter: ',', columns: [a, b, a]}\n",
    "parser: {format: delimited, delimiter: ',', columns: ['']}\n",
    "parser: {format: delimited, delimiter: ',', columns: a}\n",
    "parser: {format: delimited, delimiter: ',', header: 1}\n",
    "parser: {format: json, columns: [a]}\n",
    "parser: {format: json, header: true}\n",
    "parser: {format: json, fields: {a: b: c}}\n",
    "parser:\n  format: json\n  fields: {a: [b, c}\n",
    "parser: {[a, b]: c}\n",
    "parser: {format: json, ? fields : {}}\n",
    "parser: {format: json}  # trailing\n",
    "parser: {\"format\":\"json\"}\n",
    "parser: {format:json}\n",
    "parser:\n  format: |-\n    json\n",
    "parser: !<tag:yaml.org,2002:map> {format: json}\n",
    "parser: {format: \"json\\x41\"}\n",
    "parser: {format: \"a\\\n  b\"}\n",
    "\u{feff}parser: {format: json}\n",
    "\u{feff}\u{feff}parser: {format: json}\n",
    "\u{feff}schemas: 1\n",
    "\u{feff}parser:\n  format: nope\n",
    "parser: {format: json}\n...\n---\n",
    "parser:\n  - format: json\n",
    "   parser: {format: json}\n",
    "parser: {format: json,}\n",
    "parser: {format: json, fields: {id: /id,}}\n",
    "parser: {format: 'it''s'}\n",
    "parser: {format: json\n  , fields: {}}\n",
    "parser:\n  format: delimited\n  delimiter: ,\n  fields: {a: 0}\n",
    "parser:\n  format: kv\n  pair_delimiter: \" \"\n  key_value_delimiter: =\n",
    "parser: {format: x, a: [1, [2, [3]], {b: {c: d}}], e: \"\"}\n",
    "parser: {format: x, a: 0x1F, b: 1_000, c: .5, d: +1, e: 1e3}\n",
    "parser:\n  format: json\n  fields:\n    ? id\n    : /id\n",
    "parser:\n  format: json\n  fields:\n    id:   /id   \n",
    "parser:\n  format: json\n  fields: {\n    id: /id\n  }\n",
    "parser: {format: json, fields: {id: /id}}\nresp: {schema: {name: o, version: 1}, strict: yes}\nschemas: [{name: o, version: 1, fields: []}]\n",
    "parser:\n  format: json\n  # a comment\n  fields: # another\n    id: /id # third\n",
    "",
    "# only a comment\n",
    "---\n",
    "--- {}\n",
    "{}",
    "[]",
    "x",
    "parser: {format: json}\n---\nresp: {}\n",
    "parser: {format: json}\n...\n",
    "%YAML 1.2\n---\nparser: {format: json}\n",
    "schemas: &all []\n",
    "schemas: !!seq []\n",
    "parser: {format: json}\nresp: *missing\n",
    "resp:\n  schema: {name: order, version: !!int 1}\n",
    "resp:\n  schema: {name: order, version: &v 1}\n",
    "resp:\n  schema:\n    name: order\n    version: !!int\n      1\n",
    "resp:\n  schema: {name: order, version: ! 1}\n",
    "resp:\n  schema: {name: order, version:}\n",
    "resp:\n  schema:\n    name: order\n    version:\n",
    "resp:\n  schema:\n    name: order\n    version: # none\n  strict: true\n",
    "resp:\n  schema:\n    version: 1\n    name:\n",
    "? [a]\n: b\n",
    "? parser\n: {format: json}\n",
    "\"parser\": {\"format\": \"json\"}\n",
    "'parser': {'format': 'kv', 'pair_delimiter': ' ', 'key_value_delimiter': '='}\n",
    "parser:\n  format: json\n  format: kv\n",
    "parser:\r\n  format: delimited\r\n  delimiter: \",\"\r\n  fields: {id: \"0\"}\r\n",
    "parser:\n\tformat: json\n",
    "parser: {format: delimited, delimiter: \"\\t\", fields: {id: 0}}\n",
    "parser: {format: delimited, delimiter: \"😀\", fields: {id: 0}}\n",
    "parser: {format: delimited, delimiter: \"é\", fields: {\"é\": 0}}\nmapper: {schema: {name: o, version: 1}}\nschemas: [{name: o, version: 1, fields: [{name: é, type: string}]}]\n",
    "parser: {format: kv, pair_delimiter: '', key_value_delimiter: '='}\n",
    "parser: {format: json, fields: {id: /id}, bodies: [{path: /id, format: delimited, delimiter: ',', fields: {first: 0}}]}\n",
    "parser:\n  format: json\n  fields:\n    id: |\n      /id\n",
    "parser:\n  format: json\n  fields:\n    id: >-\n      /id\n",
    "parser: {format: x, a: {b: [1, 2.5, -3, true, ~, 'q', \"d\"]}, c: null}\n",
    "parser: {format: json, empty_as_none: yes}\n",
    "parser: {format: json, empty_as_none: TRUE, none_values: [-, ~, '']}\n",
    "schemas: [{name: o, version: 0001, fields: []}, {name: o, version: 1, fields: []}]\n",
    "mapper:\n  schema: {name: order, version: 1}\n  rules:\n    - target: id\n      from: id\n      via:\n        - split: {separator: '-', index: 0}\n          trim:\n",
];

const JSON: [&str; 26] = [
    "",
    "   ",
    "{}",
    "[]",
    "1",
    "{} {}",
    "{}]",
    "{\"parser\": }",
    "\u{feff}{}",
    "\u{feff}{\"schemas\": 1}",
    "\u{feff}\u{feff}{}",
    r#"{"parser": {"format": "json", "fields": {"id": "/id", "id": "/key"}}}"#,
    r#"{"resp": {"schema": {"name": "order", "version": "1"}}}"#,
    r#"{"resp": {"schema": {"name": "order", "version": 1.0}}}"#,
    r#"{"resp": {"schema": {"name": "order", "version": -1}}}"#,
    r#"{"resp": {"schema": {"name": "order", "version": 4294967296}}}"#,
    r#"{"resp": {"schema": {"name": "order", "version": 18446744073709551616}}}"#,
    r#"{"parser": {"format": "x", "a": [0, -0, 1, -1, 1.0, -0.0, 1e2, 1E-7, 0.0001, 0.00001, 1e15, 1e16, 123456789012345678, 18446744073709551615, 18446744073709551616, -9223372036854775808, -9223372036854775809, 2.5e-308, 5e-324, 1.7976931348623157e308, 0.1, 100000000000000000000]}}"#,
    r#"{"parser": {"format": "x", "a": 1e400}}"#,
    r#"{"parser": {"format": "x", "a": -1e400}}"#,
    r#"{"parser": {"format": "x", "a": 1e-400}}"#,
    r#"{"parser": {"format": "x", "a": "\ud800"}}"#,
    r#"{"parser": {"format": "x", "\ud83d\ude00": "\u00e9\n"}}"#,
    r#"{"parser": {"format": "json", "fields": {"id": "/id"}, "empty_as_none": true, "none_values": ["-"]}}"#,
    r#"{"parser": {"format": "delimited", "delimiter": ",", "fields": {"id": "0"}}, "parser": {}}"#,
    r#"{"schemas": [{"name": "o", "version": 1, "fields": [{"name": "a", "type": "int", "list": true, "max_items": 2}]}], "mapper": {"schema": {"name": "o", "version": 1}, "rules": [{"target": "a", "constant": "1"}]}}"#,
];

#[derive(Debug)]
struct Pad {
    width: usize,
    fill: char,
}

impl Op for Pad {
    fn apply<'a>(&'a self, text: &'a str) -> Option<Cow<'a, str>> {
        let missing = self.width.saturating_sub(text.chars().count());
        Some(Cow::Owned(
            std::iter::repeat_n(self.fill, missing)
                .chain(text.chars())
                .collect(),
        ))
    }

    fn name(&self) -> &str {
        "pad"
    }
}

#[derive(Debug)]
struct Upper;

impl Op for Upper {
    fn apply<'a>(&'a self, text: &'a str) -> Option<Cow<'a, str>> {
        Some(Cow::Owned(text.to_uppercase()))
    }

    fn name(&self) -> &str {
        "upper"
    }
}

#[derive(Debug)]
struct Replace(Vec<(String, String)>);

impl Op for Replace {
    fn apply<'a>(&'a self, text: &'a str) -> Option<Cow<'a, str>> {
        let replaced = self.0.iter().find(|(from, _)| from == text);
        Some(Cow::Borrowed(replaced.map_or(text, |(_, to)| to.as_str())))
    }

    fn name(&self) -> &str {
        "relabel"
    }
}

#[derive(Debug)]
struct FixedWidth(Vec<Range<usize>>);

impl Parser for FixedWidth {
    type Path = Range<usize>;

    fn name(&self) -> &str {
        "fixed_width"
    }

    fn path(&self, path: &str) -> Option<Range<usize>> {
        self.0.get(path.parse::<usize>().ok()?).cloned()
    }

    fn read<'a>(
        &self,
        raw: &'a str,
        paths: &[Range<usize>],
        values: &mut [Option<Cow<'a, str>>],
    ) -> Result<(), Malformed> {
        for (path, value) in paths.iter().zip(values) {
            *value = raw.get(path.clone()).map(Cow::Borrowed);
        }
        Ok(())
    }
}

fn invalid(name: &str) -> SpecError {
    SpecError::InvalidArgument {
        name: name.into(),
        value: "0".into(),
    }
}

/// The registry of the Rust tests, which the Kotlin tests define alike.
fn registry() -> Registry {
    Registry::new()
        .op("pad", |arguments: &mut Arguments| {
            let width: usize = arguments.integer("width")?;
            if width == 0 {
                return Err(arguments.spec_error("width", invalid("pad.width")));
            }
            let fill = if arguments.contains_key("fill") {
                arguments.character("fill")?
            } else {
                ' '
            };
            Ok(Arc::new(Pad { width, fill }) as Arc<dyn Op>)
        })
        .and_then(|registry| {
            registry.op("relabel", |arguments: &mut Arguments| {
                let pairs = arguments
                    .map("pairs")?
                    .into_iter()
                    .map(|(from, to)| Ok((from.to_owned(), to.string()?)))
                    .collect::<Result<_, LoadError>>()?;
                Ok(Arc::new(Replace(pairs)) as Arc<dyn Op>)
            })
        })
        .and_then(|registry| {
            registry.op("upper", |_: &mut Arguments| {
                Ok(Arc::new(Upper) as Arc<dyn Op>)
            })
        })
        .and_then(|registry| {
            registry.format("fixed_width", |arguments: &mut Arguments| {
                if arguments.contains_key("padding") {
                    arguments.character("padding")?;
                }
                let mut columns = Vec::new();
                let mut start = 0;
                for width in arguments.list("widths")? {
                    let size: usize = width.integer()?;
                    if size == 0 {
                        return Err(width.spec_error(invalid("fixed_width.widths")));
                    }
                    columns.push(start..start + size);
                    start += size;
                }
                Ok(FixedWidth(columns))
            })
        })
        .expect("names are free")
}
