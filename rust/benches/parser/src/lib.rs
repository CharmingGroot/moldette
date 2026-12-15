//! Parser specs of the benchmark workloads, built with the parser builder only.

use std::hint::black_box;

use moldette_bench_support::{BATCHES, Size, Workload, cases, per_input};
use moldette_parser::{Format, ParserSpec};

/// Nesting depths of the `json/depth` cases (#236).
pub const DEPTHS: [usize; 4] = [1, 2, 4, 8];

const ACCESS_LOG_PATTERN: &str = r#"^(?P<remote_addr>\S+) \S+ \S+ \[(?P<time_local>[^\]]+)\] "(?P<method>\S+) (?P<uri>\S+) (?P<protocol>[^"]+)" (?P<status>\d{3}) (?P<bytes>\d+|-) "(?P<referer>[^"]*)" "(?P<agent>[^"]*)" "(?P<forwarded_for>[^"]*)"$"#;

pub fn parser_spec(workload: Workload) -> ParserSpec {
    let (format, fields, empty_as_none): (Format, &[(&str, &str)], bool) = match workload {
        Workload::AccessLog => (
            Format::Regex {
                pattern: ACCESS_LOG_PATTERN.to_owned(),
            },
            &[
                ("remote_addr", "remote_addr"),
                ("time_local", "time_local"),
                ("method", "method"),
                ("uri", "uri"),
                ("protocol", "protocol"),
                ("status", "status"),
                ("bytes", "bytes"),
                ("referer", "referer"),
                ("agent", "agent"),
                ("forwarded_for", "forwarded_for"),
            ],
            true,
        ),
        Workload::OrderExport => (
            Format::Delimited { delimiter: ',' },
            &[
                ("id", "0"),
                ("placed_at", "1"),
                ("customer", "2"),
                ("product", "3"),
                ("quantity", "4"),
                ("unit_price", "5"),
                ("gift", "6"),
                ("note", "7"),
            ],
            true,
        ),
        Workload::OrderApi => (
            Format::Json,
            &[
                ("id", "/id"),
                ("status", "/status"),
                ("customer", "/customer/id"),
                ("city", "/customer/address/city"),
                ("first_sku", "/items/0/sku"),
                ("first_quantity", "/items/0/quantity"),
                ("total", "/total"),
                ("paid", "/paid"),
                ("created_at", "/created_at"),
                ("coupon", "/coupon"),
            ],
            false,
        ),
        Workload::OrderEvents => (
            Format::Kv {
                pair_delimiter: ' ',
                key_value_delimiter: '=',
            },
            &[
                ("id", "id"),
                ("time", "ts"),
                ("customer", "customer"),
                ("amount", "amount"),
                ("paid", "paid"),
                ("channel", "ch"),
                ("note", "note"),
            ],
            false,
        ),
    };
    let builder = fields
        .iter()
        .fold(ParserSpec::builder(format), |builder, &(name, path)| {
            builder.field(name, path)
        });
    let builder = if empty_as_none {
        builder.empty_as_none()
    } else {
        builder
    };
    builder.build().expect("valid parser spec")
}

/// A spec reading `/id` and the `id` of an object nested `depth` levels below
/// the root, with `Small`-size records in which every level also holds an
/// array of objects that the parser skips.
pub fn nested_json(depth: usize) -> (ParserSpec, Vec<String>) {
    let path = "/a".repeat(depth) + "/id";
    let spec = ParserSpec::builder(Format::Json)
        .field("id", "/id")
        .field("nested_id", path)
        .build()
        .expect("valid parser spec");
    let records = Size::Small
        .indices()
        .map(|i| {
            (0..=depth).rev().fold(String::new(), |inner, level| {
                let child = if inner.is_empty() {
                    String::new()
                } else {
                    format!(",\"a\":{inner}")
                };
                format!("{{\"id\":\"L{level}-{i}\",\"items\":[{{\"sku\":\"B-{i}\"}}]{child}}}")
            })
        })
        .collect();
    (spec, records)
}

/// Mean allocations per record of each case, at most the first batch size,
/// as `<layer>/<format>/<case>` and a count rounded to two decimals. Counts
/// are zero unless the calling binary uses `CountingAllocator` (#64).
pub fn allocations_per_record() -> Vec<String> {
    let mut rows = Vec::new();
    for workload in Workload::ALL {
        let spec = parser_spec(workload);
        for case in cases(workload, &BATCHES[..1], |i, size| workload.raw(i, size)) {
            let count = per_input(&case.inputs, |raw| {
                let _ = black_box(spec.parse(raw));
            });
            rows.push(format!(
                "parser/{}/{} {count:.2}",
                workload.format(),
                case.name
            ));
        }
    }
    for depth in DEPTHS {
        let (spec, records) = nested_json(depth);
        let count = per_input(&records, |raw| {
            let _ = black_box(spec.parse(raw));
        });
        rows.push(format!("parser/json/depth/{depth} {count:.2}"));
    }
    rows
}

#[cfg(test)]
mod tests {
    use moldette_bench_support::{Size, Workload, same_fields};

    use super::{DEPTHS, nested_json, parser_spec};

    #[test]
    fn parses_raw_records_into_the_workload_fields() {
        for workload in Workload::ALL {
            let spec = parser_spec(workload);
            for size in Size::ALL {
                for i in size.indices() {
                    let raw = workload.raw(i, size);
                    let parsed = spec.parse(&raw).expect("record parses");
                    assert!(
                        same_fields(&parsed, &workload.fields(i, size)),
                        "{workload:?} {size:?} {i}: {parsed:?}"
                    );
                }
            }
        }
    }

    #[test]
    fn nested_json_reads_the_innermost_id() {
        for depth in DEPTHS {
            let (spec, records) = nested_json(depth);
            for (i, raw) in records.iter().enumerate() {
                let parsed = spec.parse(raw).expect("record parses");
                let (outer, inner) = (format!("L0-{i}"), format!("L{depth}-{i}"));
                assert_eq!(
                    parsed.iter().collect::<Vec<_>>(),
                    [("id", outer.as_str()), ("nested_id", inner.as_str())],
                    "{raw}"
                );
            }
        }
    }
}
