//! Which format descriptions and time zone names the `timestamp` op accepts,
//! and what it reads. `F` lines give a format and `ok` or `error`, `Z` lines
//! a time zone name and `ok` or `error`. `T` lines give the formats, the
//! default year, offset and time zone (`-` for none), the reference time in
//! Unix seconds (`-` for none), the text, the value of a timestamp field (as
//! in the mapper cases) and the text the op writes to a string field.

use moldette_core::{Context, Field, FieldRecord, OutputSchema, Timestamp, Type, Value};
use moldette_mapper::{MapperSpec, Rule, TimestampDefaults};

use crate::json;

const FORMATS: &[&str] = &[
    "",
    "[year]-[month]-[day]",
    "[year]-[month]-[day] [hour]:[minute]:[second]",
    "[day]/[month repr:short]/[year]:[hour]:[minute]:[second] [offset_hour][offset_minute]",
    "[unix_timestamp]",
    "[unix_timestamp precision:millisecond]",
    "[unix_timestamp precision:nanosecond sign:mandatory]",
    "[month repr:long case_sensitive:false] [day padding:none], [year]",
    "[weekday repr:short], [day] [month repr:short] [year] [hour]:[minute]:[second] [offset_hour sign:mandatory][offset_minute]",
    "[hour repr:12]:[minute] [period]",
    "[hour repr:12 padding:space]:[minute] [period case:lower case_sensitive:false]",
    "[year]-[ordinal]",
    "[year base:iso_week]-W[week_number]-[weekday repr:monday]",
    "[year]-W[week_number repr:sunday]-[weekday repr:sunday one_indexed:false]",
    "[year]-W[week_number repr:monday]-[weekday repr:monday]",
    "[year repr:century][year repr:last_two]-[month]-[day]",
    "[year repr:last_two]-[month]-[day]",
    "[month]/[day] [hour]:[minute]",
    "[month repr:short] [day padding:space] [hour]:[minute]:[second]",
    "[year]-[month]-[day]T[hour]:[minute]:[second].[subsecond]",
    "[year]-[month]-[day]T[hour]:[minute]:[second].[subsecond digits:3]",
    "[year]-[month]-[day][optional [T[hour]:[minute]]]",
    "[first [[year]-[month]-[day]] [[day].[month].[year]]]",
    "[first]",
    "[year]-[month]-[day] [ignore count:3][hour]",
    "[year]-[month]-[day][end]",
    "[year]-[month]-[day][end trailing_input:discard]",
    "\\[[year]\\]",
    "[YEAR]-[Month]-[DAY repr:x]",
    "[YEAR]-[Month]-[DAY]",
    "[year sign:mandatory]-[month]-[day]",
    "[year padding:none]-[month padding:none]-[day padding:none]",
    "[year]-[month]-[day] [offset_hour]:[offset_minute]:[offset_second]",
    "[year]-[month]-[day] [minute]",
    "[year]-[month]-[day] [hour]:[second]",
    "[year]-[month]-[day]  [hour]",
    "[ year ]",
    "[year padding:zero padding:none]-[month]-[day]",
    "[year padding:none padding:bogus]",
    "[year",
    "[foo]",
    "[year repr:bogus]",
    "[hour repr:long]",
    "[optional]",
    "[optional [x] [y]]",
    "[optional format:false [x]]",
    "[optional format:true [x]]",
    "[optional[x]]",
    "[first foo:bar [x]]",
    "[day [x]]",
    "[ignore]",
    "[ignore count:0]",
    "[ignore count:+2]",
    "[ignore count:65536]",
    "[year padding:]",
    "[year :x]",
    "[year padding]",
    "\\x",
    "]",
    "[]",
    "[year]]",
    "[month repr:numerical case_sensitive:false]",
    "[year repr:last_two sign:mandatory]-[month]-[day]",
    "[year range:standard]",
    "[year range:bogus]",
];

struct Case {
    formats: &'static [&'static str],
    year: Option<i32>,
    offset: Option<&'static str>,
    time_zone: Option<&'static str>,
    reference: Option<i64>,
    texts: &'static [&'static str],
}

const NOV_2026: i64 = 1_795_000_000;
const JAN_2027: i64 = 1_798_761_600;

const CASES: &[Case] = &[
    Case {
        formats: &[
            "[year]-[month]-[day]",
            "[year]-[month]-[day] [hour]:[minute]:[second]",
        ],
        year: None,
        offset: None,
        time_zone: None,
        reference: None,
        texts: &[
            "2023-11-14",
            "2023-11-14 22:13:20",
            "2023-02-29",
            "2024-02-29",
            "2023-11-14 24:00:00",
            "2023-11-14 23:59:60",
            "0000-01-01",
            "9999-12-31 23:59:59",
            "-001-01-01",
            "2023-1-14",
            "",
        ],
    },
    Case {
        formats: &[
            "[day]/[month repr:short]/[year]:[hour]:[minute]:[second] [offset_hour][offset_minute]",
        ],
        year: None,
        offset: None,
        time_zone: None,
        reference: None,
        texts: &[
            "14/Nov/2023:22:13:20 +0900",
            "14/nov/2023:22:13:20 +0900",
            "14/Nov/2023:22:13:20 -0000",
            "14/Nov/2023:22:13:20 +2400",
            "14/Nov/2023:22:13:20 +2559",
            "14/Nov/2023:22:13:20 +2600",
            "14/Nov/2023:22:13:20 0900",
            "31/Dec/9999:23:59:59 -0100",
        ],
    },
    Case {
        formats: &["[unix_timestamp]", "[unix_timestamp precision:millisecond]"],
        year: None,
        offset: None,
        time_zone: None,
        reference: None,
        texts: &[
            "1700000000",
            "-1",
            "+1",
            "253402300799",
            "253402300800",
            "-377705116800",
            "-377705116801",
            "1700000000123",
            "12345678901234",
            "123456789012345",
        ],
    },
    Case {
        formats: &[
            "[unix_timestamp precision:nanosecond sign:mandatory]",
            "[unix_timestamp precision:microsecond].[subsecond]",
        ],
        year: None,
        offset: None,
        time_zone: None,
        reference: None,
        texts: &[
            "+1700000000123456789",
            "1700000000123456789",
            "-1",
            "1700000000123456.5",
            "+99999999999999999999999",
        ],
    },
    Case {
        formats: &[
            "[month repr:long case_sensitive:false] [day padding:none], [year]",
            "[weekday repr:short], [day] [month repr:short] [year] [hour]:[minute]:[second] [offset_hour sign:mandatory][offset_minute]",
        ],
        year: None,
        offset: None,
        time_zone: None,
        reference: None,
        texts: &[
            "NOVEMBER 4, 2023",
            "november 14, 2023",
            "Nov 4, 2023",
            "Tue, 14 Nov 2023 22:13:20 +0900",
            "Mon, 14 Nov 2023 22:13:20 +0900",
            "Tue, 14 Nov 2023 22:13:20 0900",
            "Sep 1, 2023",
            "September 1, 2023",
            "Sept 1, 2023",
        ],
    },
    Case {
        formats: &[
            "[hour repr:12]:[minute] [period]",
            "[hour repr:12 padding:space]:[minute] [period case:lower case_sensitive:false]",
        ],
        year: Some(2026),
        offset: Some("+09:00"),
        time_zone: None,
        reference: None,
        texts: &[
            "12:30 AM", "12:30 PM", "01:05 PM", " 1:05 pm", "1:05 PM", "13:05 PM", "00:05 AM",
            "11:59 pm", "11:59 Pm",
        ],
    },
    Case {
        formats: &[
            "[year]-[ordinal]",
            "[year base:iso_week]-W[week_number]-[weekday repr:monday]",
            "[year]-S[week_number repr:sunday]-[weekday repr:sunday one_indexed:false]",
            "[year]-M[week_number repr:monday]-[weekday repr:monday]",
        ],
        year: None,
        offset: None,
        time_zone: None,
        reference: None,
        texts: &[
            "2023-001",
            "2023-365",
            "2023-366",
            "2024-366",
            "2023-000",
            "2020-W01-1",
            "2020-W53-7",
            "2021-W53-1",
            "2023-W00-1",
            "2023-S00-0",
            "2023-S01-6",
            "2023-S53-6",
            "2023-M00-1",
            "2023-M01-7",
            "2023-M52-1",
        ],
    },
    Case {
        formats: &[
            "[year repr:century][year repr:last_two]-[month]-[day]",
            "[year repr:last_two]-[month]-[day]",
            "[year sign:mandatory]-[month]-[day]",
        ],
        year: None,
        offset: None,
        time_zone: None,
        reference: None,
        texts: &[
            "2023-11-14",
            "-123-11-14",
            "+2023-11-14",
            "-0001-01-01",
            "23-11-14",
            "7-11-14",
            "+-11-14",
        ],
    },
    Case {
        formats: &[
            "[year repr:last_two]-[month]-[day]",
            "[month]/[day] [hour]:[minute]",
        ],
        year: Some(1999),
        offset: Some("-05:30"),
        time_zone: None,
        reference: None,
        texts: &["23-11-14", "11/14 22:13", "02/29 00:00"],
    },
    Case {
        formats: &["[year repr:century][year repr:last_two]-[month]-[day]"],
        year: Some(1999),
        offset: None,
        time_zone: None,
        reference: None,
        texts: &["2026-11-07", "2024-02-29", "1999-02-29", "2023-02-29"],
    },
    Case {
        formats: &[
            "[year repr:century][year repr:last_two]-[month]-[day]",
            "[month]/[day]",
        ],
        year: None,
        offset: None,
        time_zone: None,
        reference: Some(NOV_2026),
        texts: &["1999-11-07", "2024-02-29", "11/07", "02/29"],
    },
    Case {
        formats: &[
            "[optional [[year repr:century]]][year repr:last_two]-[month]-[day]",
            "[first [[year repr:century][year repr:last_two]] [[year repr:last_two]]]/[month]/[day]",
            "[year base:iso_week repr:century][year repr:last_two].[month].[day]",
            "[year base:iso_week repr:century][year base:iso_week repr:last_two]-W[week_number]-[weekday repr:monday]",
        ],
        year: Some(1999),
        offset: None,
        time_zone: None,
        reference: None,
        texts: &[
            "2026-11-07",
            "26-11-07",
            "2026/11/07",
            "26/11/07",
            "2026.11.07",
            "2026-W45-6",
        ],
    },
    Case {
        formats: &[
            "[month]/[day] [hour]:[minute]",
            "[month repr:short] [day padding:space] [hour]:[minute]:[second]",
        ],
        year: None,
        offset: None,
        time_zone: None,
        reference: Some(JAN_2027),
        texts: &[
            "12/31 23:59",
            "01/01 00:01",
            "06/30 12:00",
            "07/02 12:00",
            "Dec 31 23:59:59",
            "Jan  1 00:00:01",
            "Feb 29 12:00:00",
            "02/29 00:00",
        ],
    },
    Case {
        formats: &["[month]/[day] [hour]:[minute]"],
        year: None,
        offset: Some("+09:00"),
        time_zone: None,
        reference: Some(NOV_2026),
        texts: &["11/18 09:30", "05/20 00:00", "05/21 00:00"],
    },
    Case {
        formats: &["[month]/[day] [hour]:[minute]"],
        year: None,
        offset: None,
        time_zone: None,
        reference: None,
        texts: &["11/18 09:30"],
    },
    Case {
        formats: &[
            "[year]-[month]-[day]T[hour]:[minute]:[second].[subsecond]",
            "[year]-[month]-[day]T[hour]:[minute]:[second].[subsecond digits:3]Z",
        ],
        year: None,
        offset: None,
        time_zone: None,
        reference: None,
        texts: &[
            "2023-11-14T22:13:20.5",
            "2023-11-14T22:13:20.123456789",
            "2023-11-14T22:13:20.1234567891234",
            "2023-11-14T22:13:20.123456789012345678901234567890123",
            "2023-11-14T22:13:20.1234567890123456789012345678901234",
            "2023-11-14T22:13:20.",
            "2023-11-14T22:13:20.120Z",
            "2023-11-14T22:13:20.12Z",
        ],
    },
    Case {
        formats: &[
            "[year]-[month]-[day][optional [T[hour]:[minute]]]",
            "[first [[year]-[month]-[day]] [[day].[month].[year]]]",
            "[first]",
        ],
        year: None,
        offset: None,
        time_zone: None,
        reference: None,
        texts: &[
            "2023-11-14",
            "2023-11-14T22:13",
            "2023-11-14T22",
            "14.11.2023",
            "",
        ],
    },
    Case {
        formats: &[
            "[year]-[month]-[day] [ignore count:3][hour]",
            "[year]-[month]-[day][end trailing_input:discard]",
            "\\[[year]\\]",
        ],
        year: None,
        offset: None,
        time_zone: None,
        reference: None,
        texts: &[
            "2023-11-14 abc22",
            "2023-11-14 é22",
            "2023-11-14 trailing",
            "[2023]",
        ],
    },
    Case {
        formats: &[
            "[YEAR]-[Month]-[DAY]",
            "[year padding:none]-[month padding:none]-[day padding:none]",
            "[year]-[month]-[day] [offset_hour]:[offset_minute]:[offset_second]",
        ],
        year: None,
        offset: None,
        time_zone: None,
        reference: None,
        texts: &[
            "2023-1-4",
            "99-1-4",
            "2023-11-14 +09:00:30",
            "2023-11-14 -00:30:00",
            "2023-11-14 +23:59:00",
            "2023-11-14 +25:00:00",
        ],
    },
    Case {
        formats: &[
            "[year]-[month]-[day] [minute]",
            "[year]-[month]-[day] [hour]:[second]",
        ],
        year: None,
        offset: None,
        time_zone: None,
        reference: None,
        texts: &["2023-11-14 30", "2023-11-14 22:30"],
    },
    Case {
        formats: &[
            "[year]-[month]-[day] [hour]:[minute]",
            "[year]-[month]-[day]",
            "[year]-[month]-[day] [hour]:[minute] [offset_hour sign:mandatory]:[offset_minute]",
        ],
        year: None,
        offset: None,
        time_zone: Some("Europe/Berlin"),
        reference: None,
        texts: &[
            "2026-01-15 12:00",
            "2026-07-15 12:00",
            "2026-03-29 01:59",
            "2026-03-29 02:00",
            "2026-03-29 02:30",
            "2026-03-29 03:00",
            "2026-10-25 01:59",
            "2026-10-25 02:00",
            "2026-10-25 02:30",
            "2026-10-25 03:00",
            "2026-03-29",
            "2026-07-15 12:00 +09:00",
            "-9999-01-01 00:00",
            "9999-12-31 23:59",
        ],
    },
    Case {
        formats: &[
            "[year]-[month]-[day] [hour]:[minute]",
            "[year]-[month]-[day]",
        ],
        year: None,
        offset: None,
        time_zone: Some("America/New_York"),
        reference: None,
        texts: &[
            "2026-03-08 02:30",
            "2026-03-08 03:30",
            "2026-11-01 00:59",
            "2026-11-01 01:00",
            "2026-11-01 01:59",
            "2026-11-01 02:00",
        ],
    },
    Case {
        formats: &[
            "[year]-[month]-[day]",
            "[year]-[month]-[day] [hour]:[minute]",
        ],
        year: None,
        offset: None,
        time_zone: Some("Atlantic/Azores"),
        reference: None,
        texts: &[
            "2026-03-28",
            "2026-03-29",
            "2026-03-29 00:30",
            "2026-03-29 01:00",
            "2026-10-25",
            "2026-10-25 00:30",
            "2026-10-25 01:00",
        ],
    },
    Case {
        formats: &["[year]-[month]-[day] [hour]:[minute]"],
        year: None,
        offset: None,
        time_zone: Some("Australia/Lord_Howe"),
        reference: None,
        texts: &[
            "2026-04-05 01:29",
            "2026-04-05 01:45",
            "2026-04-05 02:00",
            "2026-10-04 02:15",
            "2026-10-04 02:30",
        ],
    },
    Case {
        formats: &["[year]-[month]-[day] [hour]:[minute]"],
        year: None,
        offset: None,
        time_zone: Some("Asia/Seoul"),
        reference: None,
        texts: &["2026-11-18 09:30", "1988-06-15 12:00"],
    },
    Case {
        formats: &["[month repr:short] [day padding:space] [hour]:[minute]:[second]"],
        year: None,
        offset: None,
        time_zone: Some("America/New_York"),
        reference: Some(JAN_2027),
        texts: &[
            "Jul  2 12:00:00",
            "Jul  2 11:00:00",
            "Dec 31 19:00:00",
            "Mar  8 02:30:00",
        ],
    },
    Case {
        formats: &["[month]/[day] [hour]:[minute]"],
        year: Some(2026),
        offset: None,
        time_zone: Some("Europe/Berlin"),
        reference: None,
        texts: &["03/29 02:30", "10/25 02:30", "02/29 12:00"],
    },
];

const TIME_ZONES: &[&str] = &[
    "Europe/Berlin",
    "America/New_York",
    "Asia/Seoul",
    "UTC",
    "Etc/UTC",
    "Etc/GMT+1",
    "Etc/GMT-14",
    "Asia/Calcutta",
    "US/Eastern",
    "europe/berlin",
    "EUROPE/BERLIN",
    " Europe/Berlin",
    "Europe/Berlin ",
    "Europe/Atlantis",
    "Etc/Unknown",
    "+01:00",
    "Z",
    "GMT+1",
    "UTC+1",
    "",
];

pub(crate) fn write() {
    let schema = OutputSchema::builder("cases", 1)
        .field(Field::new("t", Type::Timestamp))
        .build()
        .expect("valid schema");
    for format in FORMATS {
        let ok = MapperSpec::builder(schema.clone())
            .rule(Rule::new("t", "v").timestamp([*format]))
            .build()
            .is_ok();
        println!("F\t{}\t{}", json(format), if ok { "ok" } else { "error" });
    }
    for name in TIME_ZONES {
        let ok = MapperSpec::builder(schema.clone())
            .rule(Rule::new("t", "v").timestamp_with(
                ["[year]-[month]-[day]"],
                TimestampDefaults::new().time_zone(*name),
            ))
            .build()
            .is_ok();
        println!("Z\t{}\t{}", json(name), if ok { "ok" } else { "error" });
    }
    for case in CASES {
        let mut defaults = TimestampDefaults::new();
        if let Some(year) = case.year {
            defaults = defaults.year(year);
        }
        if let Some(offset) = case.offset {
            defaults = defaults.offset(offset);
        }
        if let Some(time_zone) = case.time_zone {
            defaults = defaults.time_zone(time_zone);
        }
        let rule = |target: &str| {
            Rule::new(target, "v").timestamp_with(case.formats.iter().copied(), defaults.clone())
        };
        let typed = MapperSpec::builder(schema.clone())
            .rule(rule("t"))
            .build()
            .expect("valid formats");
        let text_schema = OutputSchema::builder("cases", 1)
            .field(Field::new("t", Type::String))
            .build()
            .expect("valid schema");
        let written = MapperSpec::builder(text_schema)
            .rule(rule("t"))
            .build()
            .expect("valid formats");
        let context = match case.reference {
            Some(seconds) => Context::with_reference(Timestamp::new(seconds, 0, 0).expect("time")),
            None => Context::default(),
        };
        for text in case.texts {
            let mut record = FieldRecord::new();
            record.insert("v", *text);
            let value = match typed.map_with(&record, &context).get("t") {
                Some(Value::Timestamp(t)) => {
                    format!("ts:{},{},{}", t.seconds(), t.nanos(), t.offset_seconds())
                }
                None => "none".to_owned(),
                Some(other) => panic!("unexpected value {other:?}"),
            };
            let text_value = match written.map_with(&record, &context).get("t") {
                Some(Value::Str(s)) => format!("str:{}", json(s)),
                None => "none".to_owned(),
                Some(other) => panic!("unexpected value {other:?}"),
            };
            println!(
                "T\t{}\t{}\t{}\t{}\t{}\t{}\t{value}\t{text_value}",
                serde_json::to_string(case.formats).expect("formats"),
                case.year.map_or("-".to_owned(), |y| y.to_string()),
                case.offset.unwrap_or("-"),
                case.time_zone.unwrap_or("-"),
                case.reference.map_or("-".to_owned(), |r| r.to_string()),
                json(text),
            );
        }
    }
}
