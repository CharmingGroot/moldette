//! Mapper specs of the benchmark workloads, built with the rule builder only.

use std::hint::black_box;

use moldette_bench_support::{BATCHES, Workload, borrowed, cases, per_input};
use moldette_core::{Field, FieldRecord, OutputSchema, Type};
use moldette_mapper::{MapperSpec, Rule};

const STATUS_CLASSES: [(&str, &str); 5] = [
    ("1", "informational"),
    ("2", "success"),
    ("3", "redirection"),
    ("4", "client_error"),
    ("5", "server_error"),
];

pub fn mapper_spec(workload: Workload) -> MapperSpec {
    let rules = match workload {
        Workload::AccessLog => vec![
            Rule::new("client", "forwarded_for")
                .fallback("remote_addr")
                .split(',', 0)
                .trim(),
            Rule::new("time", "time_local").timestamp([
                "[day]/[month repr:short]/[year]:[hour]:[minute]:[second] [offset_hour][offset_minute]",
            ]),
            Rule::new("path", "uri").split('?', 0),
            Rule::new("http_version", "protocol").extract(r"^HTTP/(\d(?:\.\d)?)$"),
            Rule::new("status_class", "status")
                .extract(r"^(\d)")
                .lookup(STATUS_CLASSES),
            Rule::new("user_agent", "agent"),
            Rule::constant("site", "web-01"),
        ],
        Workload::OrderExport => vec![
            Rule::new("placed_at", "placed_at")
                .timestamp(["[year]-[month]-[day] [hour]:[minute]:[second]"]),
            Rule::new("gift", "gift").lookup([("yes", "true"), ("no", "false")]),
        ],
        Workload::OrderApi => Vec::new(),
        Workload::OrderEvents => {
            vec![Rule::new("channel", "channel").lookup([("w", "web"), ("s", "store")])]
        }
    };
    rules
        .into_iter()
        .fold(MapperSpec::builder(workload.schema()), |builder, rule| {
            builder.rule(rule)
        })
        .build()
        .expect("valid mapper spec")
}

/// Records each iteration of a [`Rules`] case maps.
pub const RULE_RECORDS: usize = 1024;

/// Rule sets that stress the regular expressions and the expressions of the
/// mapper (#222, #341). Every rule reads the field `message`. `Classify`
/// matches all its patterns in one search per record; `Extract` runs one search
/// per rule, so a record is searched `rules` times. `Combine` has one
/// expression per rule, which combines four of 20 conditions.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Rules {
    Classify { rules: usize, unicode: bool },
    Extract { rules: usize },
    Combine { rules: usize },
}

impl Rules {
    pub const ALL: [Rules; 9] = [
        Rules::Classify {
            rules: 10,
            unicode: false,
        },
        Rules::Classify {
            rules: 100,
            unicode: false,
        },
        Rules::Classify {
            rules: 10,
            unicode: true,
        },
        Rules::Classify {
            rules: 100,
            unicode: true,
        },
        Rules::Extract { rules: 1 },
        Rules::Extract { rules: 5 },
        Rules::Extract { rules: 20 },
        Rules::Combine { rules: 20 },
        Rules::Combine { rules: 200 },
    ];

    pub fn name(self) -> String {
        match self {
            Rules::Classify { rules, unicode } => {
                let classes = if unicode { "unicode" } else { "ascii" };
                format!("classify/{classes}/{rules}")
            }
            Rules::Extract { rules } => format!("extract/{rules}"),
            Rules::Combine { rules } => format!("combine/{rules}"),
        }
    }

    pub fn spec(self) -> MapperSpec {
        let mut schema = OutputSchema::builder("messages", 1);
        let mut rules = Vec::new();
        match self {
            Rules::Classify {
                rules: count,
                unicode,
            } => {
                schema = schema.field(Field::new("kind", Type::String));
                let patterns = (0..count).map(|i| {
                    let pattern = if unicode {
                        format!(r"\w+ code={i:03} \d+ ms")
                    } else {
                        format!(r"(?-u:\w)+ code={i:03} (?-u:\d)+ ms")
                    };
                    (pattern, format!("class{i}"))
                });
                rules.push(Rule::new("kind", "message").classify_with(patterns, "other"));
            }
            Rules::Extract { rules: count } => {
                for k in 0..count {
                    let target = format!("part{k}");
                    schema = schema.field(Field::new(target.as_str(), Type::String));
                    rules.push(Rule::new(target, "message").extract(format!(r"key{k}=(\w+)")));
                }
            }
            Rules::Combine { rules: count } => {
                let condition = |i: usize| match i % 20 {
                    i @ 0..10 => format!(r#"matches(message, "code=\\d*{i} ")"#),
                    i => format!(
                        r#"((int(extract(message, "(\\d+) ms")) > {}) ?? false)"#,
                        i * 45
                    ),
                };
                for k in 0..count {
                    let target = format!("is{k}");
                    schema = schema.field(Field::new(target.as_str(), Type::Bool));
                    let [a, b, c, d] =
                        [k, k / 20 + 7 * k + 3, 11 * k + 5, 13 * k + 9].map(condition);
                    let text = if k % 4 == 0 {
                        let one = |condition| format!("if({condition}, 1, 0)");
                        format!("{} + {} + {} + {} >= 2", one(a), one(b), one(c), one(d))
                    } else {
                        format!("{a} && {b} || {c} && !{d}")
                    };
                    rules.push(Rule::expression(target, text));
                }
            }
        }
        let schema = schema.build().expect("valid schema");
        rules
            .into_iter()
            .fold(MapperSpec::builder(schema), |builder, rule| {
                builder.rule(rule)
            })
            .build()
            .expect("valid mapper spec")
    }

    /// `count` records with one owned `message` field of 80 to 250 bytes,
    /// which a case maps as they are or borrows with `borrowed` as a parser
    /// output does. A quarter of the messages hold a non-ASCII word, and a
    /// third of the `classify` messages match no rule.
    pub fn records(self, count: usize) -> Vec<FieldRecord<'static>> {
        (0..count)
            .map(|i| {
                let word = if i % 4 == 0 { "café" } else { "cafe" };
                let message = match self {
                    Rules::Classify { rules, .. } | Rules::Combine { rules } => format!(
                        "worker{w} {word} job {i} finished code={code:03} {ms} ms after retry {r} on queue q{q}",
                        w = i % 7,
                        code = i % (rules + rules / 2),
                        ms = 10 + i % 900,
                        r = i % 3,
                        q = i % 5,
                    ),
                    Rules::Extract { .. } => (0..20)
                        .map(|k| format!("key{k}=v{i}x{k}"))
                        .chain([word.to_owned()])
                        .collect::<Vec<_>>()
                        .join(" "),
                };
                let mut record = FieldRecord::new();
                record.insert("message", message);
                record
            })
            .collect()
    }
}

/// The bytes of the `message` fields of `records`, for MB/s.
pub fn message_bytes(records: &[FieldRecord<'_>]) -> u64 {
    records
        .iter()
        .filter_map(|record| record.get("message"))
        .map(|message| message.len() as u64)
        .sum()
}

/// Mean allocations per record of each case, at most the first batch size,
/// as `<layer>/<format>/<case>` and a count rounded to two decimals. Counts
/// are zero unless the calling binary uses `CountingAllocator` (#64).
pub fn allocations_per_record() -> Vec<String> {
    let mut rows = Vec::new();
    for workload in Workload::ALL {
        let spec = mapper_spec(workload);
        for case in cases(workload, &BATCHES[..1], |i, size| workload.fields(i, size)) {
            let records: Vec<_> = case.inputs.iter().map(borrowed).collect();
            let count = per_input(&records, |record| {
                black_box(spec.map(record));
            });
            rows.push(format!(
                "mapper/{}/{} {count:.2}",
                workload.format(),
                case.name
            ));
        }
    }
    for rules in Rules::ALL {
        let spec = rules.spec();
        let owned = rules.records(RULE_RECORDS);
        let records: Vec<_> = owned.iter().map(borrowed).collect();
        let count = per_input(&records, |record| {
            black_box(spec.map(record));
        });
        rows.push(format!("mapper/{} {count:.2}", rules.name()));
        let count = per_input(&owned, |record| {
            black_box(spec.map(record));
        });
        rows.push(format!("mapper/{}/owned {count:.2}", rules.name()));
    }
    rows
}

#[cfg(test)]
mod tests {
    use moldette_bench_support::{Size, Workload, borrowed, same_mapped};
    use moldette_core::Value;

    use super::{RULE_RECORDS, Rules, mapper_spec};

    #[test]
    fn maps_workload_fields_into_the_workload_output() {
        for workload in Workload::ALL {
            let spec = mapper_spec(workload);
            for size in Size::ALL {
                for i in size.indices() {
                    let fields = workload.fields(i, size);
                    let mapped = spec.map(&borrowed(&fields));
                    assert!(
                        same_mapped(&mapped, &workload.mapped(i, size)),
                        "{workload:?} {size:?} {i}: {mapped:?}"
                    );
                }
            }
        }
    }

    #[test]
    fn rule_cases_classify_and_extract_every_record() {
        for rules in Rules::ALL {
            let spec = rules.spec();
            let records = rules.records(RULE_RECORDS);
            let mut classified = 0;
            for record in &records {
                let mapped = spec.map(record);
                match rules {
                    Rules::Classify { .. } => {
                        if let Some(Value::Str(kind)) = mapped.get("kind")
                            && kind != "other"
                        {
                            classified += 1;
                        }
                    }
                    Rules::Extract { rules: count } | Rules::Combine { rules: count } => {
                        assert_eq!(mapped.iter().count(), count, "{}", rules.name());
                    }
                }
            }
            if let Rules::Classify { .. } = rules {
                assert!(
                    (RULE_RECORDS / 2..RULE_RECORDS).contains(&classified),
                    "{}: {classified}",
                    rules.name()
                );
            }
        }
    }
}
