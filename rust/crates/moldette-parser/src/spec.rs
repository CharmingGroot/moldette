use std::borrow::Cow;

use moldette_core::{FieldRecord, Malformed, RegexLimits, SpecError, validate_field_names};

use crate::custom::{CustomFormat, CustomPaths, Parser};
use crate::delimited::DelimitedColumns;
use crate::json::JsonPaths;
use crate::kv::{KvKeys, ValueEnd};
use crate::regex::RegexGroups;
use crate::slots::with_slots;
use crate::telemetry;
use crate::text::without_line_break;
use regex::CaptureLocations;

/// The format of the raw records a spec parses.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum Format {
    /// One JSON object per record. A field path is a JSON Pointer (RFC 6901),
    /// with `""` for the whole record. Strings are unescaped and other
    /// non-null values keep their JSON text.
    Json,
    /// One line per record, split into columns at `delimiter`. A field path
    /// is a zero-based column index such as `"0"`. A column starting with
    /// `"` is quoted: it may contain the delimiter, and `""` inside it stands
    /// for one quote. Spaces and tabs around the quotes are skipped, and a
    /// column without quotes keeps them. A trailing line break is ignored. The
    /// delimiter cannot be `"`, `\n` or `\r`.
    Delimited { delimiter: char },
    /// One record searched with `pattern` in the syntax of the `regex` crate.
    /// A field path is the name of a capture group, and a group that takes
    /// no part in the match leaves its field absent. The pattern may match
    /// anywhere, so `^` and `$` are needed to match the whole record. A
    /// trailing line break is ignored, and a record without a match is
    /// malformed.
    Regex { pattern: String },
    /// One record of key-value pairs such as logfmt, split into pairs at
    /// `pair_delimiter` and each pair into key and value at the first
    /// `key_value_delimiter`. A field path is a key, and the first pair with
    /// that key gives the value. Consecutive pair delimiters count as one. A
    /// value starting with `"` is quoted: it may contain both delimiters and
    /// uses the backslash escapes of JSON strings. A key with no
    /// `key_value_delimiter` leaves its field absent, and a pair with an empty
    /// key is malformed. A trailing line break is ignored. The delimiters must
    /// differ and cannot be `"`, `\n` or `\r`. Where a value without quotes
    /// ends is set with [`ParserSpecBuilder::value_end`].
    Kv {
        pair_delimiter: char,
        key_value_delimiter: char,
    },
    /// One record of any text. The only field path is `"text"`, the whole
    /// record without its trailing line break, and no record is malformed
    /// (#334).
    Text,
    /// One record read by a [`Parser`] defined by the caller. A field path is
    /// resolved by [`Parser::path`] when the spec is built, and a trailing
    /// line break is removed before [`Parser::read`].
    Custom(CustomFormat),
}

impl Format {
    pub fn custom(parser: impl Parser + 'static) -> Self {
        Self::Custom(CustomFormat::new(parser))
    }

    fn name(&self) -> &str {
        match self {
            Self::Json => "json",
            Self::Delimited { .. } => "delimited",
            Self::Regex { .. } => "regex",
            Self::Kv { .. } => "kv",
            Self::Text => "text",
            Self::Custom(format) => format.name(),
        }
    }
}

/// A validated description of how to parse raw records. Immutable once
/// built.
///
/// Two specs are equal when they are built from equal formats, fields, bodies,
/// `empty_as_none`, `none_values`, `ignored`, `columns`, `header` and
/// `value_end` settings
/// and regex limits, so a custom format must share its parser.
#[derive(Debug, Clone)]
pub struct ParserSpec {
    format: Format,
    fields: Vec<(String, String)>,
    paths: Paths,
    bodies: Vec<Body>,
    field_count: usize,
    empty_as_none: bool,
    none_values: Vec<String>,
    ignored: Vec<String>,
    /// The paths of the fields, the bodies and `ignored`, when there are any
    /// of the last.
    known: Option<Paths>,
    columns: Vec<String>,
    header: bool,
    value_end: ValueEnd,
    regex_limits: RegexLimits,
}

/// Buffers that [`ParserSpec::parse_into`] reuses from one record to the
/// next. Used by `moldette::Pipeline`; not part of the documented API (#223).
#[doc(hidden)]
#[derive(Debug, Default)]
pub struct ParseScratch {
    locations: Option<CaptureLocations>,
}

#[derive(Debug, Clone)]
enum Paths {
    Json(JsonPaths),
    Delimited(DelimitedColumns),
    Regex(RegexGroups),
    Kv(KvKeys),
    Text,
    Custom(CustomPaths),
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Body {
    path: String,
    spec: ParserSpec,
}

enum Emitted<'t> {
    Text(Cow<'t, str>),
    List(Vec<Cow<'t, str>>),
}

impl Emitted<'_> {
    fn into_owned(self) -> Emitted<'static> {
        match self {
            Self::Text(text) => Emitted::Text(Cow::Owned(text.into_owned())),
            Self::List(items) => Emitted::List(
                items
                    .into_iter()
                    .map(|item| Cow::Owned(item.into_owned()))
                    .collect(),
            ),
        }
    }
}

impl ParserSpec {
    pub fn builder(format: Format) -> ParserSpecBuilder {
        ParserSpecBuilder {
            format,
            fields: Vec::new(),
            bodies: Vec::new(),
            empty_as_none: false,
            none_values: Vec::new(),
            ignored: Vec::new(),
            columns: Vec::new(),
            header: false,
            value_end: ValueEnd::default(),
            regex_limits: RegexLimits::default(),
        }
    }

    pub fn format(&self) -> &Format {
        &self.format
    }

    /// Whether the first record of an input is a header rather than a record
    /// (#125). The caller, which splits the input, gives that record to
    /// [`check_header`](Self::check_header) instead of
    /// [`parse`](Self::parse).
    pub fn has_header(&self) -> bool {
        self.header
    }

    /// Checks that the header `raw` starts with the names of `columns`, in
    /// their order, and returns the names of the columns that follow them.
    /// Without `columns`, any header is accepted.
    pub fn check_header(&self, raw: &str) -> Result<Vec<String>, Malformed> {
        match &self.paths {
            Paths::Delimited(columns) => columns.check_header(raw),
            _ => Ok(Vec::new()),
        }
    }

    /// Parses one raw record. Values borrow from `raw` where possible, and a
    /// missing or null value is left absent. A JSON path that reads every
    /// element of an array gives a list (#150).
    pub fn parse<'a>(&'a self, raw: &'a str) -> Result<FieldRecord<'a>, Malformed> {
        let mut record = FieldRecord::with_capacity(self.field_count);
        self.fill(raw, &mut record, None)?;
        Ok(record)
    }

    #[doc(hidden)]
    pub fn scratch(&self) -> ParseScratch {
        ParseScratch {
            locations: match &self.paths {
                Paths::Regex(groups) => groups.capture_locations(),
                _ => None,
            },
        }
    }

    /// Parses one raw record like [`ParserSpec::parse`] into `record`, which
    /// is cleared first, reusing the buffers of `scratch`.
    #[doc(hidden)]
    pub fn parse_into<'a>(
        &'a self,
        raw: &'a str,
        record: &mut FieldRecord<'a>,
        scratch: &mut ParseScratch,
    ) -> Result<(), Malformed> {
        record.clear();
        self.fill(raw, record, scratch.locations.as_mut())
    }

    fn fill<'a>(
        &'a self,
        raw: &'a str,
        record: &mut FieldRecord<'a>,
        locations: Option<&mut CaptureLocations>,
    ) -> Result<(), Malformed> {
        telemetry::parse_span(|| self.format.name()).in_scope(|| {
            self.read(
                raw,
                &mut |name, value| match value {
                    Emitted::Text(text) => record.insert(name, text),
                    Emitted::List(items) => record.insert_list(name, items),
                },
                locations,
            )
        })
    }

    /// The fields of `raw` that the spec neither reads nor ignores, sorted and
    /// without repetition, in the path notation of the format (#252). A field of
    /// a body follows ``body `path`: ``.
    ///
    /// Only the `json` and `kv` formats name their fields; another format, and a
    /// record its format cannot read, gives none. In a `json` record, the
    /// elements of an array that no path names are not fields.
    pub fn unknown_fields(&self, raw: &str) -> Vec<String> {
        let mut unknown = self.known.as_ref().unwrap_or(&self.paths).unknown(raw);
        if !self.bodies.is_empty() {
            let mut items = vec![None; self.paths.list_count()];
            with_slots(self.fields.len() + self.bodies.len(), |values| {
                if self.paths.find(raw, values, &mut items, None).is_err() {
                    return;
                }
                for (body, text) in self
                    .bodies
                    .iter()
                    .zip(values.iter().skip(self.fields.len()))
                {
                    if let Some(text) = text.as_ref().filter(|text| !self.is_none(text)) {
                        let fields = body.spec.unknown_fields(text);
                        unknown.extend(
                            fields
                                .into_iter()
                                .map(|field| format!("body `{}`: {field}", body.path)),
                        );
                    }
                }
            });
        }
        unknown.sort_unstable();
        unknown.dedup();
        unknown
    }

    fn read<'s, 't>(
        &'s self,
        raw: &'t str,
        sink: &mut dyn FnMut(&'s str, Emitted<'t>),
        locations: Option<&mut CaptureLocations>,
    ) -> Result<(), Malformed> {
        let mut items = vec![None; self.paths.list_count()];
        with_slots(self.fields.len() + self.bodies.len(), |values| {
            self.paths
                .find(raw, values, &mut items, locations)
                .inspect_err(|_| telemetry::malformed(|| self.format.name()))?;
            self.emit(values, &mut items, sink)
        })
    }

    fn emit<'s, 't>(
        &'s self,
        values: &mut [Option<Cow<'t, str>>],
        items: &mut [Option<Vec<Cow<'t, str>>>],
        sink: &mut dyn FnMut(&'s str, Emitted<'t>),
    ) -> Result<(), Malformed> {
        let mut values = values
            .iter_mut()
            .map(|value| value.take().filter(|value| !self.is_none(value)));
        for (i, ((name, _), value)) in self.fields.iter().zip(values.by_ref()).enumerate() {
            match (items.get_mut(i).and_then(Option::take), value) {
                (Some(mut list), _) => {
                    list.retain(|item| !self.is_none(item));
                    sink(name, Emitted::List(list));
                }
                (None, Some(value)) => sink(name, Emitted::Text(value)),
                (None, None) => {}
            }
        }
        for (body, text) in self.bodies.iter().zip(values) {
            let Some(text) = text else { continue };
            telemetry::body_span(&body.path, || body.spec.format.name())
                .in_scope(|| match text {
                    Cow::Borrowed(text) => body.spec.read(text, sink, None),
                    Cow::Owned(text) => body.spec.read(
                        &text,
                        &mut |name, value| {
                            sink(name, value.into_owned());
                        },
                        None,
                    ),
                })
                .map_err(|err| Malformed::new(format!("body `{}`: {err}", body.path)))?;
        }
        Ok(())
    }

    fn is_none(&self, value: &str) -> bool {
        (self.empty_as_none && value.is_empty())
            || self.none_values.iter().any(|none| none == value)
    }

    fn collect_names<'s>(&'s self, names: &mut Vec<&'s str>) {
        names.extend(self.fields.iter().map(|(name, _)| name.as_str()));
        for body in &self.bodies {
            body.spec.collect_names(names);
        }
    }
}

impl PartialEq for ParserSpec {
    fn eq(&self, other: &Self) -> bool {
        self.format == other.format
            && self.fields == other.fields
            && self.bodies == other.bodies
            && self.empty_as_none == other.empty_as_none
            && self.none_values == other.none_values
            && self.ignored == other.ignored
            && self.columns == other.columns
            && self.header == other.header
            && self.value_end == other.value_end
            && self.regex_limits == other.regex_limits
    }
}

impl Eq for ParserSpec {}

impl Paths {
    fn new(
        format: Format,
        paths: &[String],
        columns: &[String],
        value_end: ValueEnd,
        limits: RegexLimits,
    ) -> Result<Self, SpecError> {
        Ok(match format {
            Format::Json => Self::Json(JsonPaths::new(paths)?),
            Format::Delimited { delimiter } => {
                Self::Delimited(DelimitedColumns::new(delimiter, paths, columns)?)
            }
            Format::Regex { pattern } => Self::Regex(RegexGroups::new(&pattern, paths, limits)?),
            Format::Kv {
                pair_delimiter,
                key_value_delimiter,
            } => Self::Kv(KvKeys::new(
                pair_delimiter,
                key_value_delimiter,
                value_end,
                paths,
            )?),
            Format::Text => match paths.iter().find(|path| *path != "text") {
                Some(path) => return Err(SpecError::InvalidPath(path.clone())),
                None => Self::Text,
            },
            Format::Custom(format) => Self::Custom(format.resolve(paths)?),
        })
    }

    fn unknown(&self, raw: &str) -> Vec<String> {
        match self {
            Self::Json(paths) => paths.unknown(raw),
            Self::Kv(keys) => keys.unknown(raw),
            _ => Vec::new(),
        }
    }

    fn list_count(&self) -> usize {
        match self {
            Self::Json(paths) if paths.lists().contains(&true) => paths.lists().len(),
            _ => 0,
        }
    }

    fn find<'t>(
        &self,
        raw: &'t str,
        values: &mut [Option<Cow<'t, str>>],
        items: &mut [Option<Vec<Cow<'t, str>>>],
        locations: Option<&mut CaptureLocations>,
    ) -> Result<(), Malformed> {
        match self {
            Self::Json(paths) => paths.find(raw, values, items),
            Self::Delimited(columns) => columns.find(raw, values),
            Self::Regex(groups) => groups.find(raw, values, locations),
            Self::Kv(keys) => keys.find(raw, values),
            Self::Text => {
                values.fill(Some(Cow::Borrowed(without_line_break(raw))));
                Ok(())
            }
            Self::Custom(paths) => paths.find(raw, values),
        }
    }
}

pub struct ParserSpecBuilder {
    format: Format,
    fields: Vec<(String, String)>,
    bodies: Vec<(String, ParserSpec)>,
    empty_as_none: bool,
    none_values: Vec<String>,
    ignored: Vec<String>,
    columns: Vec<String>,
    header: bool,
    value_end: ValueEnd,
    regex_limits: RegexLimits,
}

impl ParserSpecBuilder {
    /// Declares an output field read from `path` in the raw record. The path
    /// is checked when the spec is built.
    pub fn field(mut self, name: impl Into<String>, path: impl Into<String>) -> Self {
        self.fields.push((name.into(), path.into()));
        self
    }

    /// Parses the text at `path`, in this spec's path notation, with `spec`
    /// and appends its fields; a body `spec` cannot parse makes the record malformed.
    pub fn body(mut self, path: impl Into<String>, spec: ParserSpec) -> Self {
        self.bodies.push((path.into(), spec));
        self
    }

    /// Leaves empty strings absent instead of returning them as values (#13).
    /// This also covers the text at a body path, while a body spec applies its
    /// own setting to its fields.
    pub fn empty_as_none(mut self) -> Self {
        self.empty_as_none = true;
        self
    }

    /// Leaves texts equal to one of `values`, such as `-`, absent instead of
    /// returning them as values (#95). The texts at body paths are covered
    /// as with [`empty_as_none`](Self::empty_as_none).
    pub fn none_values(mut self, values: impl IntoIterator<Item = impl Into<String>>) -> Self {
        self.none_values = values.into_iter().map(Into::into).collect();
        self
    }

    /// Leaves the fields at `paths`, and those below them, out of
    /// [`ParserSpec::unknown_fields`] (#252). The `json` and `kv` formats only;
    /// the paths are checked when the spec is built.
    pub fn ignored(mut self, paths: impl IntoIterator<Item = impl Into<String>>) -> Self {
        self.ignored = paths.into_iter().map(Into::into).collect();
        self
    }

    /// Names the columns of a `delimited` record in their order, so that a
    /// path is one of `names` instead of the number of a column (#125).
    pub fn columns(mut self, names: impl IntoIterator<Item = impl Into<String>>) -> Self {
        self.columns = names.into_iter().map(Into::into).collect();
        self
    }

    /// Marks the first record of a `delimited` input as a header; see
    /// [`ParserSpec::has_header`].
    pub fn header(mut self) -> Self {
        self.header = true;
        self
    }

    /// Sets where a value without quotes ends; the `kv` format only. The
    /// default is [`ValueEnd::PairDelimiter`].
    pub fn value_end(mut self, value_end: ValueEnd) -> Self {
        self.value_end = value_end;
        self
    }

    /// Fails a `regex` pattern whose compiled form is larger than `bytes`;
    /// 10 MiB by default (#193).
    pub fn regex_size_limit(mut self, bytes: usize) -> Self {
        self.regex_limits.size = bytes;
        self
    }

    /// Caps the lazy DFA cache of a `regex` pattern, which each thread keeps,
    /// at `bytes`; 2 MiB by default (#193).
    pub fn regex_cache_limit(mut self, bytes: usize) -> Self {
        self.regex_limits.cache = bytes;
        self
    }

    /// Accepts a `regex` pattern with look-around, backreferences, atomic
    /// groups or possessive repetitions, which may take `steps` steps on one
    /// record; a record that needs more is malformed. 0, the default, rejects
    /// such patterns (#196).
    pub fn backtrack_steps(mut self, steps: u64) -> Self {
        self.regex_limits.backtrack_steps = steps;
        self
    }

    pub fn build(self) -> Result<ParserSpec, SpecError> {
        let span =
            telemetry::build_span(|| self.format.name(), self.fields.len(), self.bodies.len());
        span.in_scope(|| self.compile().inspect_err(telemetry::spec_error))
    }

    fn compile(self) -> Result<ParserSpec, SpecError> {
        let mut names: Vec<&str> = self.fields.iter().map(|(name, _)| name.as_str()).collect();
        for (_, spec) in &self.bodies {
            spec.collect_names(&mut names);
        }
        validate_field_names(names.iter().copied())?;
        let field_count = names.len();
        let paths: Vec<String> = self
            .fields
            .iter()
            .map(|(_, path)| path)
            .chain(self.bodies.iter().map(|(path, _)| path))
            .cloned()
            .collect();
        if !matches!(self.format, Format::Delimited { .. }) {
            let argument = match self.columns.first() {
                Some(name) => Some(("columns", name.clone())),
                None => self.header.then(|| ("header", "true".to_owned())),
            };
            if let Some((name, value)) = argument {
                return Err(SpecError::InvalidArgument {
                    name: name.into(),
                    value,
                });
            }
        }
        if self.value_end == ValueEnd::NextKey && !matches!(self.format, Format::Kv { .. }) {
            return Err(SpecError::InvalidArgument {
                name: "value_end".into(),
                value: "next_key".into(),
            });
        }
        let paths_spec = Paths::new(
            self.format.clone(),
            &paths,
            &self.columns,
            self.value_end,
            self.regex_limits,
        )?;
        if let Paths::Json(json) = &paths_spec
            && let Some(i) =
                (self.fields.len()..paths.len()).find(|&i| json.lists().get(i) == Some(&true))
        {
            return Err(SpecError::InvalidPath(paths[i].clone()));
        }
        let known = match self.ignored.first() {
            None => None,
            Some(_) if matches!(self.format, Format::Json | Format::Kv { .. }) => {
                let known = [paths, self.ignored.clone()].concat();
                Some(Paths::new(
                    self.format.clone(),
                    &known,
                    &[],
                    self.value_end,
                    self.regex_limits,
                )?)
            }
            Some(path) => {
                return Err(SpecError::InvalidArgument {
                    name: "ignored".into(),
                    value: path.clone(),
                });
            }
        };
        Ok(ParserSpec {
            fields: self.fields,
            paths: paths_spec,
            format: self.format,
            bodies: self
                .bodies
                .into_iter()
                .map(|(path, spec)| Body { path, spec })
                .collect(),
            field_count,
            empty_as_none: self.empty_as_none,
            none_values: self.none_values,
            ignored: self.ignored,
            known,
            columns: self.columns,
            header: self.header,
            value_end: self.value_end,
            regex_limits: self.regex_limits,
        })
    }
}

#[cfg(test)]
mod tests {
    use moldette_core::PatternErrorKind;
    use std::borrow::Cow;
    use std::ops::Range;
    use std::panic::{self, RefUnwindSafe, UnwindSafe};
    use std::thread;

    use super::*;

    const ORDER: &str = r#"{
        "order": {"id": "A-1", "amount": 12.50, "paid": true, "memo": "", "coupon": null},
        "items": [{"sku": "B-7", "qty": 2}, {"sku": "C-3", "qty": 1}],
        "note": "line\nbreak",
        "a/b": "slash",
        "m~n": "tilde",
        "~1": "escaped tilde",
        "": "empty key"
    }"#;

    const CSV: Format = Format::Delimited { delimiter: ',' };

    #[test]
    fn text_gives_the_record_without_its_line_break() {
        let spec = ParserSpec::builder(Format::Text)
            .field("line", "text")
            .field("copy", "text")
            .build()
            .expect("valid spec");
        for (raw, text) in [
            ("order A-1\r\n", "order A-1"),
            (" \"order\nA-1\" \n\n", " \"order\nA-1\" \n"),
            ("order A-1\r", "order A-1\r"),
            ("", ""),
        ] {
            let record = spec.parse(raw).expect("every text is a record");
            for name in ["line", "copy"] {
                let value = record.get_cow(name).expect("a value");
                assert!(matches!(value, Cow::Borrowed(value) if *value == text));
            }
        }
    }

    #[test]
    fn text_has_one_path_and_no_arguments_of_other_formats() {
        for path in ["", "0", "/text", "Text"] {
            let result = ParserSpec::builder(Format::Text).field("line", path);
            assert_eq!(result.build(), Err(SpecError::InvalidPath(path.into())));
        }
        let text = || ParserSpec::builder(Format::Text).field("line", "text");
        for (builder, name) in [
            (text().ignored(["text"]), "ignored"),
            (text().columns(["text"]), "columns"),
            (text().header(), "header"),
            (text().value_end(ValueEnd::NextKey), "value_end"),
        ] {
            assert!(
                matches!(builder.build(), Err(SpecError::InvalidArgument { name: argument, .. }) if argument == name)
            );
        }
    }

    #[test]
    fn text_with_a_body_and_texts_read_as_no_value() {
        let body = ParserSpec::builder(CSV)
            .field("id", "0")
            .build()
            .expect("valid body");
        let spec = ParserSpec::builder(Format::Text)
            .field("line", "text")
            .body("text", body)
            .empty_as_none()
            .none_values(["-"])
            .build()
            .expect("valid spec");
        let record = spec.parse("A-1,3\n").expect("record is parsed");
        let fields: Vec<_> = record.iter().collect();
        assert_eq!(fields, [("line", "A-1,3"), ("id", "A-1")]);
        for raw in ["", "\n", "-"] {
            let record = spec.parse(raw).expect("record is parsed");
            assert_eq!(record.iter().count(), 0);
        }
    }

    const ACCESS_LOG: &str = r#"203.0.113.7 - - [18/Nov/2026:10:15:32 +0000] "GET /orders?id=A-1 HTTP/1.1" 200 512 "-" "curl/8.5.0""#;

    const COMBINED: &str = r#"^(?P<client>\S+) \S+ (?P<user>\S+) \[(?P<time>[^\]]+)\] "(?P<method>\S+) (?P<path>\S+) (?P<protocol>[^"]+)" (?P<status>\d{3}) (?P<bytes>\d+|-) "(?P<referer>[^"]*)" "(?P<agent>[^"]*)"$"#;

    const LOGFMT: Format = Format::Kv {
        pair_delimiter: ' ',
        key_value_delimiter: '=',
    };

    const APP_LOG: &str = r#"ts=2026-11-18T10:15:32Z level=info msg="order paid" order_id=A-1 amount=12.50 path=/orders?id=A-1"#;

    const APP_LINE: &str = r#"2026-11-18T10:00:00Z app[42]: {"order_id":"A-1","amount":12.5}"#;

    const APP_HEADER: &str = r"^(?P<time>\S+) (?P<app>[^\[]+)\[(?P<pid>\d+)\]:(?: (?P<body>.*))?$";

    const ORDER_LAYOUT: FixedWidth = FixedWidth(&[
        ("order_id", 0..6),
        ("status", 6..14),
        ("amount", 14..22),
        ("items", 22..30),
    ]);

    const FIXED_ORDER: &str = "A-1   paid    12.50   B-7;C-3 ";

    #[derive(Debug)]
    struct FixedWidth(&'static [(&'static str, Range<usize>)]);

    impl Parser for FixedWidth {
        type Path = Range<usize>;

        fn name(&self) -> &str {
            "fixed_width"
        }

        fn path(&self, path: &str) -> Option<Range<usize>> {
            self.0
                .iter()
                .find(|(name, _)| *name == path)
                .map(|(_, columns)| columns.clone())
        }

        fn read<'a>(
            &self,
            raw: &'a str,
            paths: &[Range<usize>],
            values: &mut [Option<Cow<'a, str>>],
        ) -> Result<(), Malformed> {
            let width = self.0.iter().map(|(_, columns)| columns.end).max();
            if Some(raw.len()) != width {
                return Err(Malformed::new("record width differs from the layout"));
            }
            for (columns, value) in paths.iter().zip(values) {
                *value = raw
                    .get(columns.clone())
                    .map(|text| Cow::Borrowed(text.trim_end()));
            }
            Ok(())
        }
    }

    #[derive(Debug)]
    struct PanicsOnEmpty;

    impl Parser for PanicsOnEmpty {
        type Path = ();

        fn name(&self) -> &str {
            "panics_on_empty"
        }

        fn path(&self, _: &str) -> Option<()> {
            Some(())
        }

        fn read<'a>(
            &self,
            raw: &'a str,
            _: &[()],
            values: &mut [Option<Cow<'a, str>>],
        ) -> Result<(), Malformed> {
            assert!(!raw.is_empty(), "empty record");
            values.fill(Some(Cow::Borrowed(raw)));
            Ok(())
        }
    }

    fn regex(pattern: &str) -> Format {
        Format::Regex {
            pattern: pattern.into(),
        }
    }

    fn spec(format: Format, fields: &[(&str, &str)]) -> ParserSpec {
        fields
            .iter()
            .fold(ParserSpec::builder(format), |builder, (name, path)| {
                builder.field(*name, *path)
            })
            .build()
            .expect("valid spec")
    }

    fn fields<'a>(record: &'a FieldRecord<'_>) -> Vec<(&'a str, &'a str)> {
        record.iter().collect()
    }

    #[test]
    fn returns_values_as_text_in_declared_order() {
        let spec = spec(
            Format::Json,
            &[
                ("paid", "/order/paid"),
                ("order_id", "/order/id"),
                ("amount", "/order/amount"),
                ("second_sku", "/items/1/sku"),
            ],
        );
        let record = spec.parse(ORDER).expect("valid record");
        assert_eq!(
            fields(&record),
            [
                ("paid", "true"),
                ("order_id", "A-1"),
                ("amount", "12.50"),
                ("second_sku", "C-3"),
            ]
        );
    }

    #[test]
    fn objects_and_arrays_keep_their_json_text() {
        let spec = spec(Format::Json, &[("first_item", "/items/0"), ("whole", "")]);
        let record = spec.parse(ORDER).expect("valid record");
        assert_eq!(
            record.get("first_item"),
            Some(r#"{"sku": "B-7", "qty": 2}"#)
        );
        assert_eq!(record.get("whole"), Some(ORDER.trim()));
    }

    #[test]
    fn every_element_token_reads_a_list_from_an_array() {
        let spec = ParserSpec::builder(Format::Json)
            .field("skus", "/items/-/sku")
            .field("second_sku", "/items/1/sku")
            .field("tags", "/tags/-")
            .field("notes", "/notes/-")
            .field("dash", "/order/-")
            .none_values(["-"])
            .build()
            .expect("valid spec");
        let record = spec
            .parse(
                r#"{"items": [{"sku": "B-7"}, {"qty": 1}, {"sku": "C\u002d3"}, {"sku": null}],
                    "tags": ["gift", "-", "rush"], "notes": [], "order": {"-": "x"}}"#,
            )
            .expect("valid record");
        let list = |name| {
            record
                .get_list(name)
                .map(|items| items.iter().map(AsRef::as_ref).collect::<Vec<&str>>())
        };
        assert_eq!(list("skus"), Some(vec!["B-7", "C-3"]));
        assert_eq!(record.get("second_sku"), None);
        assert_eq!(list("tags"), Some(vec!["gift", "rush"]));
        assert_eq!(list("notes"), Some(vec![]));
        assert_eq!(record.get("dash"), Some("x"));
        assert_eq!(list("dash"), None);

        let record = spec.parse(r#"{"order": {}}"#).expect("valid record");
        assert_eq!(record.get_list("skus"), None);
    }

    #[test]
    fn rejects_two_every_element_tokens_and_list_body_paths() {
        let two = ParserSpec::builder(Format::Json)
            .field("ids", "/a/-/b/-")
            .build();
        assert_eq!(
            two.map(|_| ()),
            Err(SpecError::InvalidPath("/a/-/b/-".into()))
        );
        let body = ParserSpec::builder(Format::Json)
            .body("/lines/-", spec(Format::Json, &[("id", "/id")]))
            .build();
        assert_eq!(
            body.map(|_| ()),
            Err(SpecError::InvalidPath("/lines/-".into()))
        );
    }

    #[test]
    fn missing_and_null_are_absent_and_empty_string_is_a_value() {
        let spec = spec(
            Format::Json,
            &[
                ("memo", "/order/memo"),
                ("coupon", "/order/coupon"),
                ("status", "/order/status"),
                ("through_scalar", "/order/id/x"),
                ("out_of_range", "/items/2"),
                ("leading_zero", "/items/01"),
                ("signed", "/items/+1"),
            ],
        );
        let record = spec.parse(ORDER).expect("valid record");
        assert_eq!(fields(&record), [("memo", "")]);
    }

    #[test]
    fn empty_as_none_leaves_empty_strings_absent() {
        for (format, memo, order_id, raw) in [
            (Format::Json, "/order/memo", "/order/id", ORDER),
            (CSV, "1", "0", "A-1,,12.50"),
            (CSV, "1", "0", r#"A-1,"",12.50"#),
            (
                regex("^(?P<id>[^,]*),(?P<memo>[^,]*),"),
                "memo",
                "id",
                "A-1,,12.50",
            ),
            (
                LOGFMT,
                "memo",
                "order_id",
                "order_id=A-1 memo= amount=12.50",
            ),
            (
                LOGFMT,
                "memo",
                "order_id",
                r#"order_id=A-1 memo="" amount=12.50"#,
            ),
        ] {
            let spec = ParserSpec::builder(format)
                .field("memo", memo)
                .field("order_id", order_id)
                .empty_as_none()
                .build()
                .expect("valid spec");
            let record = spec.parse(raw).expect("valid record");
            assert_eq!(fields(&record), [("order_id", "A-1")], "{raw:?}");
        }
    }

    #[test]
    fn none_values_leave_matching_texts_absent() {
        let access = regex(r"^(?P<user>\S+) (?P<bytes>\S+) (?P<agent>.*)$");
        let spec = ParserSpec::builder(access.clone())
            .field("user", "user")
            .field("bytes", "bytes")
            .field("agent", "agent")
            .none_values(["-", "n/a"])
            .build()
            .expect("valid spec");
        let cases = [
            ("- - curl", vec![("agent", "curl")]),
            ("alice 512 n/a", vec![("user", "alice"), ("bytes", "512")]),
            (
                "alice -1 --",
                vec![("user", "alice"), ("bytes", "-1"), ("agent", "--")],
            ),
        ];
        for (raw, expected) in cases {
            let record = spec.parse(raw).expect("valid record");
            assert_eq!(fields(&record), expected, "{raw:?}");
        }

        let both = ParserSpec::builder(CSV)
            .field("user", "0")
            .field("note", "1")
            .empty_as_none()
            .none_values(["-"])
            .build()
            .expect("valid spec");
        assert_eq!(fields(&both.parse("-,").expect("valid record")), []);

        let without = ParserSpec::builder(access)
            .field("user", "user")
            .build()
            .expect("valid spec");
        assert_ne!(spec, without);
        assert_eq!(
            fields(&without.parse("- - curl").expect("valid record")),
            [("user", "-")]
        );
    }

    #[test]
    fn none_values_cover_the_text_at_a_body_path() {
        let header = ParserSpec::builder(CSV)
            .field("id", "0")
            .body("1", spec(Format::Json, &[("sku", "/sku")]))
            .none_values(["-"])
            .build()
            .expect("valid spec");
        let record = header
            .parse("A-1,-")
            .expect("absent body text is not parsed");
        assert_eq!(fields(&record), [("id", "A-1")]);
    }

    #[test]
    fn pointer_escapes_match_keys_with_slash_and_tilde() {
        let spec = spec(
            Format::Json,
            &[
                ("slash", "/a~1b"),
                ("tilde", "/m~0n"),
                ("tilde_one", "/~01"),
                ("empty_key", "/"),
            ],
        );
        let record = spec.parse(ORDER).expect("valid record");
        assert_eq!(
            fields(&record),
            [
                ("slash", "slash"),
                ("tilde", "tilde"),
                ("tilde_one", "escaped tilde"),
                ("empty_key", "empty key"),
            ]
        );
    }

    #[test]
    fn rejects_invalid_pointers() {
        for path in ["order/id", "#/order", "/order~2", "/order~", "/~a"] {
            let result = ParserSpec::builder(Format::Json)
                .field("order_id", path)
                .build();
            assert_eq!(
                result.map(|_| ()),
                Err(SpecError::InvalidPath(path.into())),
                "{path:?}"
            );
        }
    }

    #[test]
    fn unescapes_strings_and_borrows_escape_free_values() {
        let spec = spec(
            Format::Json,
            &[
                ("order_id", "/order/id"),
                ("amount", "/order/amount"),
                ("note", "/note"),
            ],
        );
        let record = spec.parse(ORDER).expect("valid record");
        assert!(matches!(
            record.get_cow("order_id"),
            Some(Cow::Borrowed("A-1"))
        ));
        assert!(matches!(
            record.get_cow("amount"),
            Some(Cow::Borrowed("12.50"))
        ));
        assert!(matches!(
            record.get_cow("note"),
            Some(Cow::Owned(note)) if note == "line\nbreak"
        ));
    }

    const NESTED: &str = r#"{
        "order": {
            "customer": {"id": "C\u002d9", "tags": ["vip", "new"],
                         "addr\u0065ss": {"city": "Seoul", "zip": null}},
            "lines": [[1, 2], [3]],
            "label": "plain",
            "count": 12,
            "empty": {}
        },
        "items": [{"sku": "B-7", "size": {"w": 2}}, {"sku": "C-3", "size": {"w": 5}},
                  {"size": null}, {"size": {"w": 7}}, 4],
        "order": {"customer": {"id": "C-10", "tags": ["late"]}}
    }"#;

    fn list<'r>(record: &'r FieldRecord<'_>, name: &str) -> Option<Vec<&'r str>> {
        record
            .get_list(name)
            .map(|items| items.iter().map(AsRef::as_ref).collect())
    }

    #[test]
    fn nested_paths_read_values_under_objects_and_arrays() {
        let spec = ParserSpec::builder(Format::Json)
            .field("customer_id", "/order/customer/id")
            .field("city", "/order/customer/address/city")
            .field("zip", "/order/customer/address/zip")
            .field("country", "/order/customer/address/country")
            .field("tags", "/order/customer/tags/-")
            .field("first_line", "/order/lines/0")
            .field("second_line_first", "/order/lines/1/0")
            .field("through_text", "/order/label/x")
            .field("through_number", "/order/count/x")
            .field("through_empty", "/order/empty/x")
            .field("widths", "/items/-/size/w")
            .field("first_width", "/items/0/size/w")
            .field("second_sku", "/items/1/sku")
            .build()
            .expect("valid spec");
        let record = spec.parse(NESTED).expect("valid record");
        assert_eq!(
            fields(&record),
            [
                ("customer_id", "C-9"),
                ("city", "Seoul"),
                ("first_line", "[1, 2]"),
                ("second_line_first", "3"),
                ("first_width", "2"),
                ("second_sku", "C-3"),
            ]
        );
        assert_eq!(list(&record, "tags"), Some(vec!["vip", "new", "late"]));
        assert_eq!(list(&record, "widths"), Some(vec!["2", "5", "7"]));
        assert!(matches!(record.get_cow("customer_id"), Some(Cow::Owned(_))));
        for name in ["city", "first_line", "second_sku"] {
            assert!(
                matches!(record.get_cow(name), Some(Cow::Borrowed(_))),
                "{name}"
            );
        }
    }

    #[test]
    fn a_path_to_an_object_keeps_its_text_beside_paths_below_it() {
        let spec = spec(
            Format::Json,
            &[
                ("customer", "/order/customer"),
                ("customer_id", "/order/customer/id"),
                ("city", "/order/customer/address/city"),
                ("first_item", "/items/0"),
                ("first_sku", "/items/0/sku"),
            ],
        );
        let record = spec.parse(NESTED).expect("valid record");
        assert_eq!(
            fields(&record),
            [
                (
                    "customer",
                    r#"{"id": "C\u002d9", "tags": ["vip", "new"],
                         "addr\u0065ss": {"city": "Seoul", "zip": null}}"#
                ),
                ("customer_id", "C-9"),
                ("city", "Seoul"),
                ("first_item", r#"{"sku": "B-7", "size": {"w": 2}}"#),
                ("first_sku", "B-7"),
            ]
        );
        assert!(matches!(record.get_cow("customer"), Some(Cow::Borrowed(_))));
    }

    #[test]
    fn malformed_values_under_a_nested_path_reject_the_record() {
        let spec = spec(Format::Json, &[("id", "/order/customer/id")]);
        for raw in [
            r#"{"order": {"customer": {"id": "C-1"}"#,
            r#"{"order": {"customer": {"id": }}}"#,
            r#"{"order": {"customer": {"id": "\x"}}}"#,
            r#"{"order": {"customer": [1,]}}"#,
        ] {
            assert!(spec.parse(raw).is_err(), "{raw:?}");
        }
    }

    #[test]
    fn a_scalar_where_a_path_expects_an_object_keeps_the_record() {
        let spec = spec(
            Format::Json,
            &[("x", "/order/x"), ("y", "/items/0/y"), ("id", "/id")],
        );
        for raw in [
            r#"{"order": 1e400, "items": [1e400], "id": "A-1"}"#,
            r#"{"order": "\ud800", "items": ["\udc00"], "id": "A-1"}"#,
        ] {
            let record = spec.parse(raw).expect("valid record");
            assert_eq!(fields(&record), [("id", "A-1")], "{raw:?}");
        }
    }

    #[test]
    fn first_value_wins_for_repeated_keys() {
        let spec = spec(Format::Json, &[("id", "/id")]);
        let record = spec
            .parse(r#"{"id": "A-1", "id": "A-2"}"#)
            .expect("valid record");
        assert_eq!(fields(&record), [("id", "A-1")]);
    }

    #[test]
    fn malformed_unless_input_is_one_json_object() {
        let spec = spec(Format::Json, &[("id", "/id")]);
        for raw in [
            "",
            "{",
            r#"{"id": 1"#,
            r#"{"id": 1} {}"#,
            "[1]",
            r#""id""#,
            "null",
        ] {
            assert!(spec.parse(raw).is_err(), "{raw:?}");
        }
        assert!(
            spec.parse(r#"{"other": [1, {"x": "y"}]}"#)
                .is_ok_and(|r| r.is_empty())
        );
    }

    fn assert_same_records_across_threads(spec: &ParserSpec, inputs: &[String]) {
        let parse_all = || -> Vec<_> {
            inputs
                .iter()
                .map(|raw| spec.parse(raw).map(FieldRecord::into_owned))
                .collect()
        };
        let expected = parse_all();
        let results: Vec<_> = thread::scope(|scope| {
            let handles: Vec<_> = (0..8).map(|_| scope.spawn(parse_all)).collect();
            handles
                .into_iter()
                .map(|handle| handle.join().expect("thread finished"))
                .collect()
        });
        assert!(results.iter().all(|result| *result == expected));
    }

    #[test]
    fn one_spec_gives_the_same_records_across_threads() {
        let json = spec(
            Format::Json,
            &[("order_id", "/order/id"), ("first_sku", "/items/0/sku")],
        );
        let inputs: Vec<String> = (0..64)
            .map(|i| {
                format!(r#"{{"order": {{"id": "A-{i}"}}, "items": [{{"sku": "S\u00{i:02}"}}]}}"#)
            })
            .collect();
        assert_same_records_across_threads(&json, &inputs);

        let delimited = spec(CSV, &[("order_id", "0"), ("memo", "2")]);
        let inputs: Vec<String> = (0..64)
            .map(|i| format!(r#"A-{i},{i},"say ""{i}""""#))
            .collect();
        assert_same_records_across_threads(&delimited, &inputs);

        let access_log = spec(
            regex(COMBINED),
            &[("path", "path"), ("status", "status"), ("user", "user")],
        );
        let inputs: Vec<String> = (0..64)
            .map(|i| ACCESS_LOG.replace("A-1", &format!("A-{i}")))
            .collect();
        assert_same_records_across_threads(&access_log, &inputs);

        let app_log = spec(LOGFMT, &[("order_id", "order_id"), ("msg", "msg")]);
        let inputs: Vec<String> = (0..64)
            .map(|i| format!(r#"level=info msg="say \"{i}\"" order_id=A-{i}"#))
            .collect();
        assert_same_records_across_threads(&app_log, &inputs);

        let composed = ParserSpec::builder(regex(APP_HEADER))
            .field("pid", "pid")
            .body(
                "body",
                spec(
                    Format::Json,
                    &[("order_id", "/order_id"), ("note", "/note")],
                ),
            )
            .build()
            .expect("valid spec");
        let inputs: Vec<String> = (0..64)
            .map(|i| {
                format!(
                    r#"2026-11-18T10:00:00Z app[{i}]: {{"order_id":"A-{i}","note":"say \"{i}\""}}"#
                )
            })
            .collect();
        assert_same_records_across_threads(&composed, &inputs);

        let custom = ParserSpec::builder(Format::custom(ORDER_LAYOUT))
            .field("order_id", "order_id")
            .field("amount", "amount")
            .body(
                "items",
                spec(Format::Delimited { delimiter: ';' }, &[("sku", "1")]),
            )
            .build()
            .expect("valid spec");
        let inputs: Vec<String> = (0..64)
            .map(|i| format!("A-{i:<4}paid    {i:<8}B-7;C-{i:<2}"))
            .collect();
        assert_same_records_across_threads(&custom, &inputs);
    }

    #[test]
    fn kv_selects_values_by_key_in_declared_order() {
        let spec = spec(
            LOGFMT,
            &[
                ("amount", "amount"),
                ("order_id", "order_id"),
                ("reference", "order_id"),
                ("msg", "msg"),
                ("path", "path"),
                ("status", "status"),
            ],
        );
        for raw in [
            APP_LOG.to_owned(),
            format!("{APP_LOG}\n"),
            format!("{APP_LOG}\r\n"),
            format!("  {}  ", APP_LOG.replace(" order_id", "   order_id")),
        ] {
            let record = spec.parse(&raw).expect("valid record");
            assert_eq!(
                fields(&record),
                [
                    ("amount", "12.50"),
                    ("order_id", "A-1"),
                    ("reference", "A-1"),
                    ("msg", "order paid"),
                    ("path", "/orders?id=A-1"),
                ],
                "{raw:?}"
            );
            assert!(matches!(
                record.get_cow("msg"),
                Some(Cow::Borrowed("order paid"))
            ));
        }
    }

    #[test]
    fn kv_quoted_values_keep_delimiters_and_borrow_unless_escaped() {
        let spec = spec(
            LOGFMT,
            &[
                ("note", "note"),
                ("msg", "msg"),
                ("file", "file"),
                ("customer", "customer"),
                ("label", "label"),
            ],
        );
        let record = spec
            .parse(
                r#"note="a=b c" msg="say \"hi\"\tthen\nleave" file="C:\\orders\/a.csv" customer="Jos\u00e9 \ud83d\ude00" label=5"ruler"#,
            )
            .expect("valid record");
        assert!(matches!(
            record.get_cow("note"),
            Some(Cow::Borrowed("a=b c"))
        ));
        assert!(matches!(
            record.get_cow("msg"),
            Some(Cow::Owned(msg)) if msg == "say \"hi\"\tthen\nleave"
        ));
        assert!(matches!(
            record.get_cow("file"),
            Some(Cow::Owned(file)) if file == r"C:\orders/a.csv"
        ));
        assert!(matches!(
            record.get_cow("customer"),
            Some(Cow::Owned(customer)) if customer == "Jos\u{e9} \u{1f600}"
        ));
        assert!(matches!(
            record.get_cow("label"),
            Some(Cow::Borrowed(r#"5"ruler"#))
        ));
    }

    #[test]
    fn kv_key_without_delimiter_is_absent_and_empty_value_is_a_value() {
        let spec = spec(
            LOGFMT,
            &[
                ("retry", "retry"),
                ("order_id", "order_id"),
                ("memo", "memo"),
                ("coupon", "coupon"),
            ],
        );
        let record = spec
            .parse(r#"retry order_id=A-1 memo= coupon="""#)
            .expect("valid record");
        assert_eq!(
            fields(&record),
            [("order_id", "A-1"), ("memo", ""), ("coupon", "")]
        );

        for raw in ["", "\n", "   "] {
            assert!(spec.parse(raw).is_ok_and(|r| r.is_empty()), "{raw:?}");
        }
    }

    #[test]
    fn kv_first_pair_wins_for_repeated_keys() {
        let spec = spec(LOGFMT, &[("status", "status"), ("retry", "retry")]);
        let record = spec
            .parse("status=pending retry status=paid retry=2")
            .expect("valid record");
        assert_eq!(fields(&record), [("status", "pending")]);
    }

    #[test]
    fn kv_delimiters_are_configurable() {
        let semicolon = spec(
            Format::Kv {
                pair_delimiter: ';',
                key_value_delimiter: ':',
            },
            &[
                ("order_id", "order_id"),
                ("note", "note"),
                ("amount", "amount"),
            ],
        );
        let record = semicolon
            .parse(r#"order_id:A-1;note:"paid; in full";amount:12.50"#)
            .expect("valid record");
        assert_eq!(
            fields(&record),
            [
                ("order_id", "A-1"),
                ("note", "paid; in full"),
                ("amount", "12.50"),
            ]
        );

        let query = spec(
            Format::Kv {
                pair_delimiter: '&',
                key_value_delimiter: '=',
            },
            &[("order_id", "id"), ("page", "page")],
        );
        let record = query.parse("id=A-1&page=2").expect("valid record");
        assert_eq!(fields(&record), [("order_id", "A-1"), ("page", "2")]);
    }

    #[test]
    fn kv_skips_blanks_around_keys_and_quoted_values() {
        let cases = [
            (',', "id=A-1, qty=2", Some("A-1"), Some("2")),
            (',', " \tid=A-1,\tqty=2", Some("A-1"), Some("2")),
            (',', "id =A-1,qty\t=2", Some("A-1"), Some("2")),
            (',', "id = A-1 , qty = 2 ", Some(" A-1 "), Some(" 2 ")),
            (',', r#"id= "A, 1" , qty="2" "#, Some("A, 1"), Some("2")),
            (',', "id=A-1, ", Some("A-1"), None),
            (',', "id=A-1, , qty=2", Some("A-1"), Some("2")),
            (',', " \t", None, None),
            (' ', "id=A-1 \tqty=2", Some("A-1"), Some("2")),
            (' ', "id= qty=2", Some(""), Some("2")),
            ('\t', "id=\t qty=2", Some(""), Some("2")),
        ];
        for value_end in [ValueEnd::PairDelimiter, ValueEnd::NextKey] {
            for (pair_delimiter, raw, id, qty) in cases {
                let spec = ParserSpec::builder(Format::Kv {
                    pair_delimiter,
                    key_value_delimiter: '=',
                })
                .field("id", "id")
                .field("qty", "qty")
                .value_end(value_end)
                .build()
                .expect("valid spec");
                let record = spec.parse(raw).expect("valid record");
                assert_eq!(record.get("id"), id, "{value_end:?} {raw:?}");
                assert_eq!(record.get("qty"), qty, "{value_end:?} {raw:?}");
                assert!(spec.unknown_fields(raw).is_empty(), "{raw:?}");
            }
        }
    }

    #[test]
    fn kv_rejects_keys_with_blanks_around_them() {
        for path in [" id", "\tid", "id ", "id\t", " "] {
            let result = ParserSpec::builder(Format::Kv {
                pair_delimiter: ',',
                key_value_delimiter: '=',
            })
            .field("id", path)
            .build();
            assert_eq!(
                result.map(|_| ()),
                Err(SpecError::InvalidPath(path.into())),
                "{path:?}"
            );
        }
    }

    #[test]
    fn kv_values_up_to_the_next_key_contain_pair_delimiters() {
        let spec = ParserSpec::builder(LOGFMT)
            .field("id", "id")
            .field("buyer", "buyer")
            .field("status", "status")
            .value_end(ValueEnd::NextKey)
            .build()
            .expect("valid spec");
        let cases: [(&str, &[(&str, &str)]); 16] = [
            (
                "id=A-1 buyer=North Sea Trading status=paid",
                &[
                    ("id", "A-1"),
                    ("buyer", "North Sea Trading"),
                    ("status", "paid"),
                ],
            ),
            (
                "buyer=North  Sea   id=A-1",
                &[("id", "A-1"), ("buyer", "North  Sea")],
            ),
            ("buyer=North Sea  \n", &[("buyer", "North Sea")]),
            ("buyer= id=A-1", &[("id", "A-1"), ("buyer", "")]),
            ("buyer=  ", &[("buyer", "")]),
            ("buyer= North id=A-1", &[("id", "A-1"), ("buyer", " North")]),
            (
                "id=A-1 RUSH buyer=Sea",
                &[("id", "A-1 RUSH"), ("buyer", "Sea")],
            ),
            ("RUSH id=A-1", &[("id", "A-1")]),
            (
                "buyer=a = b =c id=A-1",
                &[("id", "A-1"), ("buyer", "a = b =c")],
            ),
            ("buyer=a=b c id=A-1", &[("id", "A-1"), ("buyer", "a=b c")]),
            (
                "buyer=see x=1 now id=A-1",
                &[("id", "A-1"), ("buyer", "see")],
            ),
            ("id=A-1 id=A 2", &[("id", "A-1")]),
            (
                r#"buyer="Sea id=B" RUSH id=A-1"#,
                &[("id", "A-1"), ("buyer", "Sea id=B")],
            ),
            (
                r#"buyer=the "Sea" id=A-1"#,
                &[("id", "A-1"), ("buyer", r#"the "Sea""#)],
            ),
            (
                "buyer=\u{bd81}\u{d574} \u{bb34}\u{c5ed} \u{c0c1}\u{d0dc}=x",
                &[("buyer", "\u{bd81}\u{d574} \u{bb34}\u{c5ed}")],
            ),
            ("", &[]),
        ];
        for (raw, expected) in cases {
            let record = spec.parse(raw).expect("valid record");
            assert_eq!(fields(&record), expected, "{raw}");
        }
        assert!(spec.parse("=x id=A-1").is_err());
        assert!(spec.parse(r#"buyer="Sea"x id=A-1"#).is_err());
        assert_eq!(
            spec.unknown_fields("RUSH id=A 1 lot=2 buyer=\"Sea\" now status=paid today"),
            ["RUSH", "lot", "now"]
        );
    }

    #[test]
    fn value_end_is_for_kv_only() {
        let build = |format, value_end| {
            ParserSpec::builder(format)
                .value_end(value_end)
                .build()
                .map(|_| ())
        };
        assert_eq!(build(LOGFMT, ValueEnd::NextKey), Ok(()));
        for format in [Format::Json, CSV] {
            assert_eq!(build(format.clone(), ValueEnd::PairDelimiter), Ok(()));
            assert_eq!(
                build(format, ValueEnd::NextKey),
                Err(SpecError::InvalidArgument {
                    name: "value_end".into(),
                    value: "next_key".into(),
                })
            );
        }
    }

    #[test]
    fn kv_rejects_quote_line_break_and_equal_delimiters() {
        for (pair_delimiter, key_value_delimiter, name, value) in [
            ('"', '=', "pair_delimiter", '"'),
            ('\n', '=', "pair_delimiter", '\n'),
            ('\r', '=', "pair_delimiter", '\r'),
            (' ', '"', "key_value_delimiter", '"'),
            (' ', '\n', "key_value_delimiter", '\n'),
            (' ', '\r', "key_value_delimiter", '\r'),
            ('=', '=', "key_value_delimiter", '='),
        ] {
            let result = ParserSpec::builder(Format::Kv {
                pair_delimiter,
                key_value_delimiter,
            })
            .field("order_id", "order_id")
            .build();
            assert_eq!(
                result.map(|_| ()),
                Err(SpecError::InvalidArgument {
                    name: name.into(),
                    value: value.into(),
                }),
                "{pair_delimiter:?} {key_value_delimiter:?}"
            );
        }
    }

    #[test]
    fn kv_rejects_keys_that_contain_a_delimiter() {
        for path in ["", "order id", "order=id"] {
            let result = ParserSpec::builder(LOGFMT).field("order_id", path).build();
            assert_eq!(
                result.map(|_| ()),
                Err(SpecError::InvalidPath(path.into())),
                "{path:?}"
            );
        }
    }

    #[test]
    fn kv_malformed_when_a_key_quote_or_escape_is_broken_in_any_pair() {
        let spec = spec(LOGFMT, &[("order_id", "order_id")]);
        for raw in [
            "order_id=A-1 =paid",
            r#"order_id=A-1 msg="open"#,
            r#"order_id=A-1 msg="done"x"#,
            r#"order_id=A-1 msg="trailing\"#,
            r#"order_id=A-1 msg="bad \q""#,
            r#"order_id=A-1 msg="\u12""#,
            r#"order_id=A-1 msg="\u+123""#,
            r#"order_id=A-1 msg="\ud83d""#,
            r#"order_id=A-1 msg="\ude00\ude00""#,
        ] {
            assert!(spec.parse(raw).is_err(), "{raw:?}");
        }
    }

    #[test]
    fn regex_selects_named_groups_in_declared_order() {
        let spec = spec(
            regex(COMBINED),
            &[
                ("status", "status"),
                ("client", "client"),
                ("path", "path"),
                ("request_path", "path"),
                ("time", "time"),
                ("referer", "referer"),
            ],
        );
        for raw in [
            ACCESS_LOG.to_owned(),
            format!("{ACCESS_LOG}\n"),
            format!("{ACCESS_LOG}\r\n"),
        ] {
            let record = spec.parse(&raw).expect("valid record");
            assert_eq!(
                fields(&record),
                [
                    ("status", "200"),
                    ("client", "203.0.113.7"),
                    ("path", "/orders?id=A-1"),
                    ("request_path", "/orders?id=A-1"),
                    ("time", "18/Nov/2026:10:15:32 +0000"),
                    ("referer", "-"),
                ],
                "{raw:?}"
            );
            assert!(matches!(
                record.get_cow("path"),
                Some(Cow::Borrowed("/orders?id=A-1"))
            ));
        }
    }

    #[test]
    fn regex_group_outside_the_match_is_absent_and_empty_group_is_a_value() {
        let spec = spec(
            regex(r"^(?P<method>[A-Z]+) (?P<path>[^?\s]*)(?:\?(?P<query>\S*))?$"),
            &[("path", "path"), ("query", "query")],
        );
        let record = spec.parse("GET /orders").expect("valid record");
        assert_eq!(fields(&record), [("path", "/orders")]);

        let record = spec.parse("GET /orders?").expect("valid record");
        assert_eq!(fields(&record), [("path", "/orders"), ("query", "")]);
    }

    #[test]
    fn regex_matches_anywhere_unless_anchored() {
        let unanchored = spec(regex(r"(?P<status>\d{3})"), &[("status", "status")]);
        let record = unanchored.parse(ACCESS_LOG).expect("valid record");
        assert_eq!(fields(&record), [("status", "203")]);

        let anchored = spec(regex(r"^(?P<status>\d{3})$"), &[("status", "status")]);
        assert!(anchored.parse(ACCESS_LOG).is_err());
        assert!(anchored.parse("200\n").is_ok());
    }

    #[test]
    fn parse_into_clears_the_record_and_parses_as_parse() {
        let paths = [("path", "path"), ("query", "query")];
        let regex = spec(
            regex(r"^(?P<method>[A-Z]+) (?P<path>[^?\s]*)(?:\?(?P<query>\S*))?$"),
            &paths,
        );
        let json = spec(Format::Json, &[("path", "/path"), ("query", "/query")]);
        for (spec, raws) in [
            (
                &regex,
                ["GET /orders?page=2", "GET /items", "not a request"],
            ),
            (
                &json,
                [
                    r#"{"path":"/orders","query":"page=2"}"#,
                    r#"{"path":"/items"}"#,
                    "{",
                ],
            ),
        ] {
            let mut record = FieldRecord::new();
            let mut scratch = spec.scratch();
            for raw in raws {
                let parsed = spec.parse_into(raw, &mut record, &mut scratch);
                match spec.parse(raw) {
                    Ok(expected) => {
                        assert!(parsed.is_ok(), "{raw}");
                        assert_eq!(record, expected, "{raw}");
                    }
                    Err(expected) => assert_eq!(parsed, Err(expected), "{raw}"),
                }
            }
        }
    }

    #[test]
    fn rejects_invalid_patterns() {
        for pattern in ["(", "[a-", r"\p{Unknown}", "(?P<id>a)(?P<id>b)"] {
            let result = ParserSpec::builder(regex(pattern))
                .field("order_id", "id")
                .build();
            assert_eq!(
                result.map(|_| ()),
                Err(SpecError::InvalidPattern {
                    name: "pattern".into(),
                    pattern: pattern.into(),
                    kind: PatternErrorKind::Syntax,
                }),
                "{pattern:?}"
            );
        }
    }

    #[test]
    fn rejects_paths_that_are_not_group_names() {
        for path in ["", "0", "1", "status ", "missing"] {
            let result = ParserSpec::builder(regex(r"^(?P<status>\d{3}) (\S+)$"))
                .field("status", path)
                .build();
            assert_eq!(
                result.map(|_| ()),
                Err(SpecError::InvalidPath(path.into())),
                "{path:?}"
            );
        }
    }

    #[test]
    fn delimited_selects_columns_by_position_in_declared_order() {
        let spec = spec(
            CSV,
            &[
                ("amount", "2"),
                ("order_id", "0"),
                ("reference", "0"),
                ("memo", "3"),
                ("coupon", "4"),
            ],
        );
        for raw in [
            "A-1,paid,12.50,,",
            "A-1,paid,12.50,,\n",
            "A-1,paid,12.50,,\r\n",
        ] {
            let record = spec.parse(raw).expect("valid record");
            assert_eq!(
                fields(&record),
                [
                    ("amount", "12.50"),
                    ("order_id", "A-1"),
                    ("reference", "A-1"),
                    ("memo", ""),
                    ("coupon", ""),
                ],
                "{raw:?}"
            );
        }
    }

    #[test]
    fn delimited_missing_column_is_absent_and_empty_column_is_a_value() {
        let spec = spec(CSV, &[("order_id", "0"), ("memo", "1"), ("coupon", "2")]);
        let record = spec.parse("A-1,").expect("valid record");
        assert_eq!(fields(&record), [("order_id", "A-1"), ("memo", "")]);

        let record = spec.parse("").expect("valid record");
        assert_eq!(fields(&record), [("order_id", "")]);
    }

    #[test]
    fn wide_records_keep_every_field_in_declared_order() {
        let names: Vec<String> = (0..40).rev().map(|i| format!("c{i}")).collect();
        let indices: Vec<String> = (0..40).rev().map(|i: usize| i.to_string()).collect();
        let expected: Vec<(&str, &str)> = names.iter().map(|n| (n.as_str(), n.as_str())).collect();
        let columns: Vec<(&str, &str)> = names
            .iter()
            .zip(&indices)
            .map(|(name, index)| (name.as_str(), index.as_str()))
            .collect();

        let raw = (0..40)
            .map(|i| format!("c{i}"))
            .collect::<Vec<_>>()
            .join(",");
        let record_spec = spec(CSV, &columns);
        let record = record_spec.parse(&raw).expect("valid record");
        assert_eq!(fields(&record), expected);

        let raw = (0..40)
            .map(|i| format!("c{i}=c{i}"))
            .collect::<Vec<_>>()
            .join(" ");
        let record_spec = spec(LOGFMT, &expected);
        let record = record_spec.parse(&raw).expect("valid record");
        assert_eq!(fields(&record), expected);
    }

    #[test]
    fn quoted_columns_keep_delimiters_and_borrow_unless_quotes_are_doubled() {
        let spec = spec(
            CSV,
            &[
                ("order_id", "0"),
                ("memo", "1"),
                ("note", "2"),
                ("label", "3"),
            ],
        );
        let record = spec
            .parse(r#""A-1","paid, in full","say ""hi""",5" ruler"#)
            .expect("valid record");
        assert!(matches!(
            record.get_cow("order_id"),
            Some(Cow::Borrowed("A-1"))
        ));
        assert!(matches!(
            record.get_cow("memo"),
            Some(Cow::Borrowed("paid, in full"))
        ));
        assert!(matches!(
            record.get_cow("note"),
            Some(Cow::Owned(note)) if note == r#"say "hi""#
        ));
        assert!(matches!(
            record.get_cow("label"),
            Some(Cow::Borrowed(r#"5" ruler"#))
        ));
    }

    #[test]
    fn blanks_around_the_quotes_of_a_column_are_skipped() {
        let columns = |format, line: &str| {
            let spec = spec(format, &[("a", "0"), ("b", "1"), ("c", "2")]);
            let record = spec.parse(line);
            record.map(|record| {
                let texts = ["a", "b", "c"].map(|name| record.get(name).map(str::to_owned));
                texts.into_iter().flatten().collect::<Vec<_>>()
            })
        };
        for (line, expected) in [
            (r#"1, "a,b", 7"#, ["1", "a,b", " 7"]),
            ("\t\"1\" , \"a\"\"b\"\t,\"\"  \r\n", ["1", "a\"b", ""]),
            (r#"1, a "b" ,"7""#, ["1", r#" a "b" "#, "7"]),
        ] {
            assert_eq!(columns(CSV, line).expect("valid record"), expected);
        }
        for (delimiter, line, expected) in [
            ('\t', "\t \"a\tb\" \t7", ["", "a\tb", "7"]),
            (' ', " \t\"a b\"\t 7", ["", "a b", "7"]),
        ] {
            let format = Format::Delimited { delimiter };
            assert_eq!(columns(format, line).expect("valid record"), expected);
        }
        for line in [r#"1, "a" b,7"#, r#"1, "a,7"#, "1,\"a\"\u{a0},7"] {
            assert!(columns(CSV, line).is_err(), "{line}");
        }
    }

    #[test]
    fn delimiter_is_configurable() {
        let line = r#"127.0.0.1 - "GET /orders?id=A-1 HTTP/1.1" 200"#;
        let space = spec(
            Format::Delimited { delimiter: ' ' },
            &[("client", "0"), ("request", "2"), ("status", "3")],
        );
        let record = space.parse(line).expect("valid record");
        assert_eq!(
            fields(&record),
            [
                ("client", "127.0.0.1"),
                ("request", "GET /orders?id=A-1 HTTP/1.1"),
                ("status", "200"),
            ]
        );

        let tab = spec(
            Format::Delimited { delimiter: '\t' },
            &[("order_id", "0"), ("memo", "1")],
        );
        let record = tab.parse("A-1\tpaid, in full").expect("valid record");
        assert_eq!(
            fields(&record),
            [("order_id", "A-1"), ("memo", "paid, in full")]
        );
    }

    #[test]
    fn rejects_quote_and_line_break_delimiters() {
        for delimiter in ['"', '\n', '\r'] {
            let result = ParserSpec::builder(Format::Delimited { delimiter })
                .field("order_id", "0")
                .build();
            assert_eq!(
                result.map(|_| ()),
                Err(SpecError::InvalidArgument {
                    name: "delimiter".into(),
                    value: delimiter.into(),
                }),
                "{delimiter:?}"
            );
        }
    }

    #[test]
    fn malformed_when_quoting_is_broken_in_any_column() {
        let spec = spec(CSV, &[("order_id", "0")]);
        for raw in [
            r#""A-1"#,
            r#""A-1"x,paid"#,
            r#"A-1,"paid"#,
            r#"A-1,"paid" x,12.50"#,
        ] {
            assert!(spec.parse(raw).is_err(), "{raw:?}");
        }
    }

    #[test]
    fn rejects_invalid_columns() {
        for column in [
            "",
            "-1",
            "+1",
            "01",
            "a",
            "/0",
            " 1",
            "99999999999999999999999",
        ] {
            let result = ParserSpec::builder(CSV).field("order_id", column).build();
            assert_eq!(
                result.map(|_| ()),
                Err(SpecError::InvalidPath(column.into())),
                "{column:?}"
            );
        }
    }

    #[test]
    fn compose_appends_body_fields_after_header_fields() {
        let body = spec(
            Format::Json,
            &[("order_id", "/order_id"), ("amount", "/amount")],
        );
        let spec = ParserSpec::builder(regex(APP_HEADER))
            .field("time", "time")
            .field("app", "app")
            .field("message", "body")
            .body("body", body)
            .build()
            .expect("valid spec");
        for raw in [APP_LINE.to_owned(), format!("{APP_LINE}\n")] {
            let record = spec.parse(&raw).expect("valid record");
            assert_eq!(
                fields(&record),
                [
                    ("time", "2026-11-18T10:00:00Z"),
                    ("app", "app"),
                    ("message", r#"{"order_id":"A-1","amount":12.5}"#),
                    ("order_id", "A-1"),
                    ("amount", "12.5"),
                ],
                "{raw:?}"
            );
            assert!(matches!(
                record.get_cow("order_id"),
                Some(Cow::Borrowed("A-1"))
            ));
        }
    }

    #[test]
    fn compose_nests_bodies_and_owns_values_read_from_unescaped_text() {
        let items = spec(
            Format::Delimited { delimiter: ';' },
            &[("first_sku", "0"), ("second_sku", "1")],
        );
        let message = ParserSpec::builder(LOGFMT)
            .field("order_id", "order_id")
            .body("items", items)
            .build()
            .expect("valid spec");

        let regex_header = ParserSpec::builder(regex(APP_HEADER))
            .field("time", "time")
            .body("body", message.clone())
            .build()
            .expect("valid spec");
        let record = regex_header
            .parse(r#"2026-11-18T10:00:00Z app[42]: order_id=A-1 items="B-7;C-3""#)
            .expect("valid record");
        let expected = [
            ("time", "2026-11-18T10:00:00Z"),
            ("order_id", "A-1"),
            ("first_sku", "B-7"),
            ("second_sku", "C-3"),
        ];
        assert_eq!(fields(&record), expected);
        assert!(matches!(
            record.get_cow("second_sku"),
            Some(Cow::Borrowed("C-3"))
        ));

        let json_header = ParserSpec::builder(Format::Json)
            .field("time", "/time")
            .body("/message", message)
            .build()
            .expect("valid spec");
        let record = json_header
            .parse(
                r#"{"time": "2026-11-18T10:00:00Z", "message": "order_id=A-1 items=\"B-7;C-3\""}"#,
            )
            .expect("valid record");
        assert_eq!(fields(&record), expected);
        assert!(matches!(
            record.get_cow("time"),
            Some(Cow::Borrowed("2026-11-18T10:00:00Z"))
        ));
        assert!(matches!(
            record.get_cow("order_id"),
            Some(Cow::Owned(order_id)) if order_id == "A-1"
        ));
        assert!(matches!(
            record.get_cow("second_sku"),
            Some(Cow::Owned(sku)) if sku == "C-3"
        ));
    }

    #[test]
    fn compose_reads_one_body_per_call() {
        let spec = ParserSpec::builder(CSV)
            .field("order_id", "0")
            .body("1", spec(Format::Json, &[("amount", "/amount")]))
            .body(
                "2",
                spec(Format::Delimited { delimiter: ';' }, &[("first_sku", "0")]),
            )
            .build()
            .expect("valid spec");
        let record = spec
            .parse(r#"A-1,"{""amount"": 12.5}",B-7;C-3"#)
            .expect("valid record");
        assert_eq!(
            fields(&record),
            [
                ("order_id", "A-1"),
                ("amount", "12.5"),
                ("first_sku", "B-7")
            ]
        );
    }

    #[test]
    fn compose_body_without_text_leaves_body_fields_absent() {
        let body = || {
            spec(
                Format::Json,
                &[("order_id", "/order_id"), ("memo", "/memo")],
            )
        };
        let strict = ParserSpec::builder(regex(APP_HEADER))
            .field("pid", "pid")
            .body("body", body())
            .build()
            .expect("valid spec");
        let lenient = ParserSpec::builder(regex(APP_HEADER))
            .field("pid", "pid")
            .body("body", body())
            .empty_as_none()
            .build()
            .expect("valid spec");

        for spec in [&strict, &lenient] {
            let record = spec
                .parse("2026-11-18T10:00:00Z app[42]:")
                .expect("valid record");
            assert_eq!(fields(&record), [("pid", "42")]);
        }

        let empty_body = "2026-11-18T10:00:00Z app[42]: ";
        assert!(strict.parse(empty_body).is_err());
        let record = lenient.parse(empty_body).expect("valid record");
        assert_eq!(fields(&record), [("pid", "42")]);

        let record = lenient
            .parse(r#"2026-11-18T10:00:00Z app[42]: {"order_id":"A-1","memo":""}"#)
            .expect("valid record");
        assert_eq!(
            fields(&record),
            [("pid", "42"), ("order_id", "A-1"), ("memo", "")]
        );
    }

    #[test]
    fn compose_malformed_when_header_or_body_does_not_match() {
        let spec = ParserSpec::builder(regex(APP_HEADER))
            .field("pid", "pid")
            .body("body", spec(Format::Json, &[("order_id", "/order_id")]))
            .build()
            .expect("valid spec");
        assert!(spec.parse(r#"app: {"order_id":"A-1"}"#).is_err());
        for raw in [
            r#"2026-11-18T10:00:00Z app[42]: {"order_id":"#,
            "2026-11-18T10:00:00Z app[42]: order_id=A-1",
        ] {
            let err = spec.parse(raw).expect_err("malformed body");
            assert!(err.reason().starts_with("body `body`: "), "{raw:?}");
        }
    }

    #[test]
    fn compose_rejects_names_repeated_across_header_and_bodies() {
        let items = spec(Format::Delimited { delimiter: ';' }, &[("sku", "0")]);
        let message = ParserSpec::builder(LOGFMT)
            .field("order_id", "order_id")
            .body("items", items)
            .build()
            .expect("valid spec");
        for repeated in ["order_id", "sku"] {
            let result = ParserSpec::builder(regex(APP_HEADER))
                .field(repeated, "pid")
                .body("body", message.clone())
                .build();
            assert_eq!(
                result.map(|_| ()),
                Err(SpecError::DuplicateField(repeated.into())),
                "{repeated:?}"
            );
        }
    }

    #[test]
    fn compose_rejects_body_paths_invalid_for_the_header_format() {
        let body = spec(Format::Json, &[("order_id", "/order_id")]);
        for (format, path) in [
            (regex(APP_HEADER), "payload"),
            (Format::Json, "message"),
            (CSV, "a"),
            (LOGFMT, ""),
            (Format::custom(ORDER_LAYOUT), "message"),
        ] {
            let result = ParserSpec::builder(format).body(path, body.clone()).build();
            assert_eq!(
                result.map(|_| ()),
                Err(SpecError::InvalidPath(path.into())),
                "{path:?}"
            );
        }
    }

    #[test]
    fn custom_reads_records_without_their_trailing_line_break() {
        let spec = spec(
            Format::custom(ORDER_LAYOUT),
            &[("order_id", "order_id"), ("reference", "order_id")],
        );
        for raw in [format!("{FIXED_ORDER}\n"), format!("{FIXED_ORDER}\r\n")] {
            let record = spec.parse(&raw).expect("valid record");
            assert_eq!(
                fields(&record),
                [("order_id", "A-1"), ("reference", "A-1")],
                "{raw:?}"
            );
        }
    }

    #[test]
    fn custom_empty_as_none_leaves_blank_columns_absent() {
        let raw = FIXED_ORDER.replace("paid", "    ");
        let strict = spec(
            Format::custom(ORDER_LAYOUT),
            &[("order_id", "order_id"), ("status", "status")],
        );
        let record = strict.parse(&raw).expect("valid record");
        assert_eq!(fields(&record), [("order_id", "A-1"), ("status", "")]);

        let lenient = ParserSpec::builder(Format::custom(ORDER_LAYOUT))
            .field("order_id", "order_id")
            .field("status", "status")
            .empty_as_none()
            .build()
            .expect("valid spec");
        let record = lenient.parse(&raw).expect("valid record");
        assert_eq!(fields(&record), [("order_id", "A-1")]);
    }

    #[test]
    fn custom_formats_are_equal_only_when_they_share_the_parser() {
        let format = Format::custom(ORDER_LAYOUT);
        assert_eq!(format.clone(), format);
        assert_ne!(Format::custom(ORDER_LAYOUT), format);
    }

    fn app_line_spec(header: Format, body: ParserSpec) -> ParserSpecBuilder {
        ParserSpec::builder(header)
            .field("time", "time")
            .field("app", "app")
            .body("body", body)
    }

    fn order_body() -> ParserSpec {
        ParserSpec::builder(Format::Json)
            .field("order_id", "/order_id")
            .body("/items", spec(CSV, &[("first_item", "0")]))
            .build()
            .expect("valid spec")
    }

    #[test]
    fn specs_built_by_the_same_calls_are_equal() {
        let build = || {
            app_line_spec(regex(APP_HEADER), order_body())
                .empty_as_none()
                .build()
                .expect("valid spec")
        };
        assert_eq!(build(), build());
        assert_eq!(build().clone(), build());
        let kv = || spec(LOGFMT, &[("order_id", "order_id"), ("amount", "amount")]);
        assert_eq!(kv(), kv());
    }

    #[test]
    fn specs_differ_in_any_declared_input() {
        let base = spec(CSV, &[("order_id", "0"), ("amount", "1")]);
        let others = [
            spec(
                Format::Delimited { delimiter: ';' },
                &[("order_id", "0"), ("amount", "1")],
            ),
            spec(CSV, &[("amount", "1"), ("order_id", "0")]),
            spec(CSV, &[("order_id", "0"), ("total", "1")]),
            spec(CSV, &[("order_id", "0"), ("amount", "2")]),
            spec(CSV, &[("order_id", "0")]),
            ParserSpec::builder(CSV)
                .field("order_id", "0")
                .field("amount", "1")
                .empty_as_none()
                .build()
                .expect("valid spec"),
            ParserSpec::builder(CSV)
                .field("order_id", "0")
                .body("1", spec(Format::Json, &[("amount", "/amount")]))
                .build()
                .expect("valid spec"),
        ];
        for other in &others {
            assert_ne!(&base, other);
        }
    }

    #[test]
    fn regex_specs_compare_patterns_as_written() {
        let digits = spec(regex(r"^(?P<id>\d+)$"), &[("id", "id")]);
        let range = spec(regex(r"^(?P<id>[0-9]+)$"), &[("id", "id")]);
        assert_eq!(digits, spec(regex(r"^(?P<id>\d+)$"), &[("id", "id")]));
        assert_ne!(digits, range);
    }

    #[test]
    fn bodies_are_compared_recursively() {
        let base = app_line_spec(regex(APP_HEADER), order_body())
            .build()
            .expect("valid spec");
        let other_body_path = ParserSpec::builder(regex(APP_HEADER))
            .field("time", "time")
            .field("app", "app")
            .body("pid", order_body())
            .build()
            .expect("valid spec");
        let nested_empty_as_none = ParserSpec::builder(Format::Json)
            .field("order_id", "/order_id")
            .body(
                "/items",
                ParserSpec::builder(CSV)
                    .field("first_item", "0")
                    .empty_as_none()
                    .build()
                    .expect("valid spec"),
            )
            .build()
            .expect("valid spec");
        let other_nested = app_line_spec(regex(APP_HEADER), nested_empty_as_none)
            .build()
            .expect("valid spec");
        assert_ne!(base, other_body_path);
        assert_ne!(base, other_nested);
    }

    #[test]
    fn custom_specs_are_equal_only_when_they_share_the_parser() {
        let format = Format::custom(ORDER_LAYOUT);
        let fields = [("order_id", "order_id"), ("status", "status")];
        assert_eq!(spec(format.clone(), &fields), spec(format.clone(), &fields));
        assert_ne!(
            spec(format.clone(), &fields),
            spec(Format::custom(ORDER_LAYOUT), &fields)
        );
        let header = |body: Format| {
            app_line_spec(regex(APP_HEADER), spec(body, &fields))
                .build()
                .expect("valid spec")
        };
        assert_eq!(header(format.clone()), header(format));
        assert_ne!(
            header(Format::custom(ORDER_LAYOUT)),
            header(Format::custom(ORDER_LAYOUT))
        );
    }

    #[test]
    fn compose_reads_custom_header_and_custom_body() {
        let header = ParserSpec::builder(Format::custom(ORDER_LAYOUT))
            .field("order_id", "order_id")
            .body(
                "items",
                spec(
                    Format::Delimited { delimiter: ';' },
                    &[("first_sku", "0"), ("second_sku", "1")],
                ),
            )
            .build()
            .expect("valid spec");
        let record = header.parse(FIXED_ORDER).expect("valid record");
        assert_eq!(
            fields(&record),
            [
                ("order_id", "A-1"),
                ("first_sku", "B-7"),
                ("second_sku", "C-3")
            ]
        );
        assert!(matches!(
            record.get_cow("second_sku"),
            Some(Cow::Borrowed("C-3"))
        ));

        let body = ParserSpec::builder(Format::Json)
            .field("time", "/time")
            .body(
                "/record",
                spec(
                    Format::custom(ORDER_LAYOUT),
                    &[("order_id", "order_id"), ("status", "status")],
                ),
            )
            .build()
            .expect("valid spec");
        let raw = format!(r#"{{"time": "2026-11-18T10:00:00Z", "record": "{FIXED_ORDER}"}}"#);
        let record = body.parse(&raw).expect("valid record");
        assert_eq!(
            fields(&record),
            [
                ("time", "2026-11-18T10:00:00Z"),
                ("order_id", "A-1"),
                ("status", "paid")
            ]
        );
        assert!(matches!(
            record.get_cow("status"),
            Some(Cow::Borrowed("paid"))
        ));

        let escaped = raw.replace("paid", r"\u0070aid");
        let record = body.parse(&escaped).expect("valid record");
        assert!(matches!(
            record.get_cow("status"),
            Some(Cow::Owned(status)) if status == "paid"
        ));

        let err = body
            .parse(r#"{"record": "A-1   paid"}"#)
            .expect_err("malformed body");
        assert!(err.reason().starts_with("body `/record`: "));
    }

    #[test]
    fn custom_parser_panic_reaches_the_caller_and_leaves_the_spec_usable() {
        let spec = spec(Format::custom(PanicsOnEmpty), &[("order_id", "any")]);
        assert!(panic::catch_unwind(|| spec.parse("").map(FieldRecord::into_owned)).is_err());

        let record = spec.parse("A-1\n").expect("valid record");
        assert_eq!(fields(&record), [("order_id", "A-1")]);
    }

    #[test]
    fn public_types_are_send_and_sync() {
        fn assert_send_sync<T: Send + Sync>() {}
        assert_send_sync::<ParserSpec>();
        assert_send_sync::<ParserSpecBuilder>();
        assert_send_sync::<Format>();
    }

    #[test]
    fn spec_stays_unwind_safe_with_custom_parsers() {
        fn assert_unwind_safe<T: UnwindSafe + RefUnwindSafe>() {}
        assert_unwind_safe::<ParserSpec>();
        assert_unwind_safe::<Format>();
    }

    #[test]
    fn regex_size_limit_bounds_the_compiled_pattern() {
        let build = |limit: Option<usize>| {
            let builder = ParserSpec::builder(Format::Regex {
                pattern: r"(?P<word>\w{500})".into(),
            })
            .field("word", "word");
            match limit {
                Some(bytes) => builder.regex_size_limit(bytes),
                None => builder,
            }
            .build()
        };
        assert!(matches!(
            build(None),
            Err(SpecError::InvalidPattern {
                kind: PatternErrorKind::Limit,
                ..
            })
        ));
        assert!(build(Some(64 << 20)).is_ok());
    }

    #[test]
    fn specs_with_other_regex_limits_differ() {
        let spec = |builder: ParserSpecBuilder| builder.field("word", "word").build();
        let regex = || {
            ParserSpec::builder(Format::Regex {
                pattern: r"(?P<word>\w+)".into(),
            })
        };
        assert_ne!(
            spec(regex()).expect("valid spec"),
            spec(regex().regex_cache_limit(4 << 20)).expect("valid spec")
        );
    }

    #[test]
    fn unknown_fields_are_the_members_that_no_path_names() {
        let record = r#"{
            "id": "A-1", "note": null, "note": 1, "a/b~c": true, "meta": {"v": 1},
            "customer": {"address": {"city": "Oslo", "zip": "0150"}, "tags": ["x"]},
            "items": [{"sku": "B-7", "qty": 2}, {"sku": "C-3", "color": "red"}],
            "raw": {"k": 1}, "pair": [{"a": 1, "b": 2}, {"c": 3}]
        }"#;
        let spec = ParserSpec::builder(Format::Json)
            .field("id", "/id")
            .field("city", "/customer/address/city")
            .field("sku", "/items/-/sku")
            .field("raw", "/raw")
            .field("first", "/pair/0/a")
            .ignored(["/meta", "/customer/tags"])
            .build()
            .expect("valid spec");
        assert_eq!(
            spec.unknown_fields(record),
            [
                "/a~1b~0c",
                "/customer/address/zip",
                "/items/-/color",
                "/items/-/qty",
                "/note",
                "/pair/0/b",
            ]
        );
        for record in [
            r#"{"id": {"x": 1}, "customer": "none", "items": {}}"#,
            "{",
            "[]",
        ] {
            assert!(spec.unknown_fields(record).is_empty(), "{record}");
        }
    }

    #[test]
    fn a_path_to_the_whole_record_names_every_field() {
        let spec = ParserSpec::builder(Format::Json)
            .field("record", "")
            .build()
            .expect("valid spec");
        assert!(spec.unknown_fields(r#"{"id": 1}"#).is_empty());
    }

    #[test]
    fn unknown_fields_cover_kv_pairs_and_bodies() {
        let body = ParserSpec::builder(Format::Json)
            .field("sku", "/sku")
            .ignored(["/qty"])
            .build()
            .expect("valid body");
        let spec = ParserSpec::builder(Format::Kv {
            pair_delimiter: ' ',
            key_value_delimiter: '=',
        })
        .field("id", "id")
        .body("detail", body)
        .none_values(["-"])
        .ignored(["level"])
        .build()
        .expect("valid spec");
        assert_eq!(
            spec.unknown_fields(
                r#"id=1 level=info flag note="a b" note=c detail="{\"sku\":\"B\",\"qty\":1,\"lot\":2}""#
            ),
            ["body `detail`: /lot", "flag", "note"]
        );
        assert!(spec.unknown_fields("id=1 detail=-").is_empty());
        assert!(spec.unknown_fields("id=1 =x").is_empty());
    }

    #[test]
    fn ignored_paths_are_checked_and_leave_the_parsed_record_as_it_is() {
        let spec = |ignored: &[&str]| {
            ParserSpec::builder(Format::Json)
                .field("id", "/id")
                .ignored(ignored.iter().copied())
                .build()
        };
        let plain = spec(&[]).expect("valid spec");
        let ignoring = spec(&["/note"]).expect("valid spec");
        assert_ne!(plain, ignoring);
        let record = r#"{"id": "A-1", "note": "x"}"#;
        assert_eq!(plain.parse(record), ignoring.parse(record));
        assert_eq!(spec(&["note"]), Err(SpecError::InvalidPath("note".into())));
        for format in [
            Format::Delimited { delimiter: ',' },
            Format::Regex {
                pattern: "(?P<id>.)".into(),
            },
        ] {
            assert_eq!(
                ParserSpec::builder(format).ignored(["1"]).build(),
                Err(SpecError::InvalidArgument {
                    name: "ignored".into(),
                    value: "1".into(),
                })
            );
        }
    }

    #[test]
    fn json_reasons_tell_empty_records_other_values_and_syntax_errors_apart() {
        let spec = ParserSpec::builder(Format::Json)
            .field("id", "/id")
            .build()
            .expect("valid spec");
        for (record, reason) in [
            ("", "the record is empty"),
            (" \t\r", "the record is empty"),
            ("[", "expected a JSON object, found an array"),
            ("[{\"id\": 1}]", "expected a JSON object, found an array"),
            ("\"a\"", "expected a JSON object, found a string"),
            ("-5", "expected a JSON object, found a number"),
            ("true", "expected a JSON object, found a bool"),
            ("null", "expected a JSON object, found null"),
            (
                "not json",
                "invalid JSON: expected ident at line 1 column 2",
            ),
            (
                "{\"id\": 1} x",
                "invalid JSON: trailing characters at line 1 column 11",
            ),
        ] {
            assert_eq!(spec.parse(record), Err(Malformed::new(reason)), "{record}");
        }
    }

    fn named_columns(names: &[&str]) -> ParserSpecBuilder {
        ParserSpec::builder(Format::Delimited { delimiter: ',' })
            .columns(names.iter().copied())
            .header()
    }

    #[test]
    fn columns_are_read_by_name() {
        let spec = named_columns(&["id", "note", "total"])
            .field("total", "total")
            .field("order", "id")
            .build()
            .expect("valid spec");
        let record = spec.parse("A-1,x,2").expect("record");
        assert_eq!(record.get("order"), Some("A-1"));
        assert_eq!(record.get("total"), Some("2"));
        assert!(spec.has_header());
        for path in ["0", "Total", ""] {
            assert_eq!(
                named_columns(&["id", "total"]).field("f", path).build(),
                Err(SpecError::InvalidPath(path.into()))
            );
        }
    }

    #[test]
    fn a_header_has_the_names_of_the_columns_at_their_positions() {
        let spec = named_columns(&["id", "net, total"])
            .build()
            .expect("valid spec");
        assert_eq!(spec.check_header("id,\"net, total\"\r\n"), Ok(vec![]));
        assert_eq!(
            spec.check_header("id,\"net, total\",tax,"),
            Ok(vec!["tax".to_owned(), String::new()])
        );
        for (header, reason) in [
            (
                "\"net, total\",id",
                "header column 0 is `net, total`, not `id`",
            ),
            ("id", "the header has no column 1, `net, total`"),
            ("", "header column 0 is ``, not `id`"),
            ("id,\"x", "quoted field is not closed"),
        ] {
            assert_eq!(spec.check_header(header), Err(Malformed::new(reason)));
        }
        let unnamed = named_columns(&[]).field("id", "0").build().expect("spec");
        assert_eq!(unnamed.check_header("a,b"), Ok(vec![]));
    }

    #[test]
    fn column_names_are_unique_and_for_delimited_records_only() {
        let invalid = |name: &str, value: &str| {
            Err(SpecError::InvalidArgument {
                name: name.into(),
                value: value.into(),
            })
        };
        assert_eq!(
            named_columns(&["a", "b", "a"]).build(),
            invalid("columns", "a")
        );
        assert_eq!(named_columns(&["a", ""]).build(), invalid("columns", ""));
        let json = || ParserSpec::builder(Format::Json);
        assert_eq!(json().columns(["a"]).build(), invalid("columns", "a"));
        assert_eq!(json().header().build(), invalid("header", "true"));
        assert_ne!(
            named_columns(&["a"]).build(),
            ParserSpec::builder(Format::Delimited { delimiter: ',' })
                .columns(["a"])
                .build()
        );
    }

    #[test]
    fn backtrack_steps_accept_and_bound_patterns_with_look_around() {
        const PATTERN: &str = r"^(?=.*HOST)(?<verb>\w+) (?<path>\S+)(?! secret)";
        let build = |pattern: &str, steps: u64| {
            ParserSpec::builder(Format::Regex {
                pattern: pattern.into(),
            })
            .field("verb", "verb")
            .backtrack_steps(steps)
            .build()
        };
        assert!(matches!(
            build(PATTERN, 0),
            Err(SpecError::InvalidPattern {
                kind: PatternErrorKind::LookAround,
                ..
            })
        ));
        assert_eq!(
            build("(?=a)(?<other>a)", 1000),
            Err(SpecError::InvalidPath("verb".into()))
        );
        let spec = build(PATTERN, 1000).expect("valid spec");
        let verb = |raw: &str| {
            let mut record = FieldRecord::new();
            let mut scratch = spec.scratch();
            let parsed = spec.parse_into(raw, &mut record, &mut scratch);
            assert_eq!(parsed, spec.parse(raw).map(|_| ()));
            parsed.map(|()| record.get("verb").map(str::to_owned))
        };
        assert_eq!(verb("GET /a HOST=b\n"), Ok(Some("GET".into())));
        assert_eq!(
            verb("GET /a"),
            Err(Malformed::new("record does not match the pattern"))
        );
        assert_eq!(
            verb(&"GET ".repeat(1000)),
            Err(Malformed::new(
                "the pattern reached the limit of `backtrack_steps`"
            ))
        );
    }
}
