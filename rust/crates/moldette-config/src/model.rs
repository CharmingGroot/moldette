use moldette_core::Type;
use moldette_mapper::Comparison;
use moldette_parser::ValueEnd;

use crate::arguments::Arguments;
use crate::cursor::{Cursor, MapReader};
use crate::error::{LoadError, LoadErrorKind, ValueKind};
use crate::node::{Node, NodeValue, Scalar, Source, key_path, reject_duplicate_keys, without_bom};
use crate::position::Position;
use crate::{json, yaml};

/// A configuration file read into its sections. Keys follow the names of the
/// layer builder methods (#14); a missing section is `None`.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct Config {
    pub schemas: Vec<SchemaEntry>,
    pub parser: Option<ParserSection>,
    pub mapper: Option<MapperSection>,
    pub resp: Option<RespSection>,
    pub limits: Option<LimitsSection>,
    pub(crate) source: Source,
}

/// Limits of the regular expressions of the configuration: sizes in MiB
/// (#193) or, for `regex_size_kib`, in KiB (#332), and the steps of the
/// patterns that need backtracking (#196).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
#[non_exhaustive]
pub struct LimitsSection {
    pub regex_size_mib: Option<u32>,
    /// Not together with `regex_size_mib`.
    pub regex_size_kib: Option<u32>,
    pub regex_cache_mib: Option<u32>,
    pub classify_cache_mib: Option<u32>,
    pub backtrack_steps: Option<u32>,
}

#[derive(Debug, Clone, Eq)]
#[non_exhaustive]
pub struct SchemaEntry {
    pub name: String,
    pub version: u32,
    pub fields: Vec<FieldEntry>,
    pub(crate) position: Option<Position>,
}

impl PartialEq for SchemaEntry {
    fn eq(&self, other: &Self) -> bool {
        (&self.name, self.version, &self.fields) == (&other.name, other.version, &other.fields)
    }
}

/// One output field, written with the key `type` for `ty`.
#[derive(Debug, Clone, Eq)]
#[non_exhaustive]
pub struct FieldEntry {
    pub name: String,
    pub ty: Type,
    pub required: bool,
    pub deprecated: bool,
    /// A list of values of `ty`, holding at most `max_items` (#150).
    pub list: bool,
    pub max_items: Option<usize>,
    pub(crate) position: Option<Position>,
}

impl PartialEq for FieldEntry {
    fn eq(&self, other: &Self) -> bool {
        (
            &self.name,
            self.ty,
            self.required,
            self.deprecated,
            self.list,
            self.max_items,
        ) == (
            &other.name,
            other.ty,
            other.required,
            other.deprecated,
            other.list,
            other.max_items,
        )
    }
}

#[derive(Debug, Clone, Eq)]
#[non_exhaustive]
pub struct ParserSection {
    pub format: FormatEntry,
    /// Field names and their paths in the raw record, in declared order.
    pub fields: Vec<(String, String)>,
    pub bodies: Vec<BodyEntry>,
    pub empty_as_none: bool,
    /// Texts read as absent, such as `-` (#95).
    pub none_values: Vec<String>,
    /// Paths of fields that are known but not read (#252).
    pub ignored: Vec<String>,
    /// The names of the columns of a `delimited` record (#125).
    pub columns: Vec<String>,
    /// Whether a `delimited` input starts with a header.
    pub header: bool,
    /// Where a `kv` value without quotes ends (#330).
    pub value_end: ValueEnd,
    pub(crate) field_positions: Vec<Option<Position>>,
}

impl PartialEq for ParserSection {
    fn eq(&self, other: &Self) -> bool {
        (
            &self.format,
            &self.fields,
            &self.bodies,
            self.empty_as_none,
            &self.none_values,
            &self.ignored,
            &self.columns,
            self.header,
            self.value_end,
        ) == (
            &other.format,
            &other.fields,
            &other.bodies,
            other.empty_as_none,
            &other.none_values,
            &other.ignored,
            &other.columns,
            other.header,
            other.value_end,
        )
    }
}

/// The `format` key with its sibling argument keys.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum FormatEntry {
    Json,
    Delimited {
        delimiter: char,
    },
    Regex {
        pattern: String,
    },
    Kv {
        pair_delimiter: char,
        key_value_delimiter: char,
    },
    Text,
    /// A parser registered by the caller, with the remaining keys of the
    /// section as its arguments.
    Custom {
        name: String,
        arguments: Arguments,
    },
}

/// A body parsed from the text at `path`, written as `path` next to the keys
/// of a parser section.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct BodyEntry {
    pub path: String,
    pub parser: ParserSection,
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct MapperSection {
    pub schema: SchemaRef,
    /// Read before the rules, which take their fields like those of the parser
    /// (#320).
    pub classifiers: Vec<ClassifierEntry>,
    pub rules: Vec<RuleEntry>,
    pub explicit_rules: bool,
}

/// A reference to an entry of `schemas`. The version is always given (#14).
#[derive(Debug, Clone, Eq)]
#[non_exhaustive]
pub struct SchemaRef {
    pub name: String,
    pub version: u32,
    pub(crate) position: Option<Position>,
}

impl PartialEq for SchemaRef {
    fn eq(&self, other: &Self) -> bool {
        (&self.name, self.version) == (&other.name, other.version)
    }
}

/// Rules that give several fields at once from one text (#320).
#[derive(Debug, Clone, Eq)]
#[non_exhaustive]
pub struct ClassifierEntry {
    /// `from`, `coalesce` or `template`.
    pub source: SourceEntry,
    pub via: Vec<OpEntry>,
    pub fields: Vec<String>,
    pub rules: Vec<ClassifierRuleEntry>,
    /// The value of each field when no rule applies.
    pub default: Vec<(String, String)>,
    pub(crate) source_positions: Vec<Option<Position>>,
    pub(crate) field_positions: Vec<Option<Position>>,
}

impl PartialEq for ClassifierEntry {
    fn eq(&self, other: &Self) -> bool {
        (
            &self.source,
            &self.via,
            &self.fields,
            &self.rules,
            &self.default,
        ) == (
            &other.source,
            &other.via,
            &other.fields,
            &other.rules,
            &other.default,
        )
    }
}

/// One rule of a classifier, with a `pattern`, a `when` or both, and the
/// value of each field it gives (#320).
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct ClassifierRuleEntry {
    pub pattern: Option<String>,
    pub when: Option<ConditionEntry>,
    pub values: Vec<(String, String)>,
}

#[derive(Debug, Clone, Eq)]
#[non_exhaustive]
pub struct RuleEntry {
    pub target: String,
    pub source: SourceEntry,
    pub fallback: Option<String>,
    pub via: Vec<OpEntry>,
    /// The value taken when no source text is read (#95).
    pub default: Option<String>,
    /// The condition under which the rule applies (#309).
    pub when: Option<ConditionEntry>,
    pub(crate) target_position: Option<Position>,
    pub(crate) source_positions: Vec<Option<Position>>,
    pub(crate) fallback_position: Option<Position>,
}

impl PartialEq for RuleEntry {
    fn eq(&self, other: &Self) -> bool {
        (
            &self.target,
            &self.source,
            &self.fallback,
            &self.via,
            &self.default,
            &self.when,
        ) == (
            &other.target,
            &other.source,
            &other.fallback,
            &other.via,
            &other.default,
            &other.when,
        )
    }
}

/// The `when` of a rule: a test on a parser field, `all` or `any` with the
/// conditions they hold (#309, #318), or a text with an expression (#341).
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum ConditionEntry {
    Test(FieldTestEntry),
    All(Vec<ConditionEntry>),
    Any(Vec<ConditionEntry>),
    Expression(String),
}

/// A parser field, the ops applied to its text and exactly one test on it.
#[derive(Debug, Clone, Eq)]
#[non_exhaustive]
pub struct FieldTestEntry {
    pub field: String,
    pub via: Vec<OpEntry>,
    pub test: TestEntry,
    pub(crate) field_position: Option<Position>,
}

impl PartialEq for FieldTestEntry {
    fn eq(&self, other: &Self) -> bool {
        (&self.field, &self.via, &self.test) == (&other.field, &other.via, &other.test)
    }
}

/// The test of a condition, written as the key `equals`, `in`, `matches`,
/// `exists`, `gt`, `gte`, `lt` or `lte`.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum TestEntry {
    Equals(String),
    In(Vec<String>),
    Matches(String),
    Exists(bool),
    /// A comparison with a number, kept as written (#318).
    Compare {
        comparison: Comparison,
        number: String,
    },
}

/// The source of a rule: exactly one of `from`, `coalesce`, `constant`,
/// `template`, `candidates` and `expr`.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum SourceEntry {
    From(String),
    Coalesce(Vec<String>),
    Constant(String),
    /// A text with `{name}` for the parser field `name` (#209).
    Template(String),
    /// Sources with their own ops; the first that gives a value is taken
    /// (#331).
    Candidates(Vec<CandidateEntry>),
    /// An expression that gives the value (#341).
    Expression(String),
}

/// One item of `candidates`: `from` or `template`, and the ops applied to its
/// text before those of the rule (#331).
#[derive(Debug, Clone, Eq)]
#[non_exhaustive]
pub struct CandidateEntry {
    pub source: SourceEntry,
    pub via: Vec<OpEntry>,
    pub(crate) source_positions: Vec<Option<Position>>,
}

impl PartialEq for CandidateEntry {
    fn eq(&self, other: &Self) -> bool {
        (&self.source, &self.via) == (&other.source, &other.via)
    }
}

/// One item of `via`: an op name, or a map from one op name to its arguments.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum OpEntry {
    Trim,
    /// Without `index`, the parts are the items of a list field (#150).
    Split {
        separator: char,
        index: Option<usize>,
    },
    Extract {
        pattern: String,
    },
    /// Every match of `pattern` replaced with `with` (#209).
    Replace {
        pattern: String,
        with: String,
    },
    Lowercase,
    Uppercase,
    /// Entries in declared order. A text not in the table takes `default`,
    /// stays as it is with `keep_unmatched`, or yields no value (#95).
    Lookup {
        table: Vec<(String, String)>,
        default: Option<String>,
        keep_unmatched: bool,
    },
    /// `year` and `offset` or `time_zone` fill what a format does not read
    /// (#95, #208).
    Timestamp {
        formats: Vec<String>,
        year: Option<i32>,
        offset: Option<String>,
        time_zone: Option<String>,
    },
    /// `(pattern, value)` rules in declared order; a text no pattern matches
    /// takes `default`, or yields no value (#151).
    Classify {
        rules: Vec<(String, String)>,
        default: Option<String>,
    },
    EmptyAsNone,
    /// An op registered by the caller.
    Custom {
        name: String,
        arguments: Arguments,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct RespSection {
    pub schema: SchemaRef,
    pub strict: bool,
}

const PARSER_KEYS: [&str; 5] = ["format", "fields", "bodies", "empty_as_none", "none_values"];

pub(crate) const BUILT_IN_FORMATS: [(&str, &[&str]); 5] = [
    ("json", &["ignored"]),
    ("delimited", &["delimiter", "columns", "header"]),
    ("regex", &["pattern"]),
    (
        "kv",
        &[
            "pair_delimiter",
            "key_value_delimiter",
            "value_end",
            "ignored",
        ],
    ),
    ("text", &[]),
];

pub(crate) const BUILT_IN_OPS: [(&str, &[&str]); 10] = [
    ("trim", &[]),
    ("split", &["separator", "index"]),
    ("extract", &["pattern"]),
    ("replace", &["pattern", "with"]),
    ("lowercase", &[]),
    ("uppercase", &[]),
    ("lookup", &["table", "default", "keep_unmatched"]),
    ("timestamp", &["formats", "year", "offset", "time_zone"]),
    ("classify", &["rules", "default"]),
    ("empty_as_none", &[]),
];

pub(crate) fn built_in_keys(
    built_in: &[(&'static str, &'static [&'static str])],
    name: &str,
) -> Option<&'static [&'static str]> {
    built_in
        .iter()
        .find(|(built_in_name, _)| *built_in_name == name)
        .map(|(_, keys)| *keys)
}

impl Config {
    /// A byte order mark at the start of `text` is skipped.
    pub fn from_yaml(text: &str) -> Result<Self, LoadError> {
        Self::decode(Source::new(yaml::read(without_bom(text))?))
    }

    /// A byte order mark at the start of `text` is skipped.
    pub fn from_json(text: &str) -> Result<Self, LoadError> {
        Self::decode(Source::new(json::read(without_bom(text))?))
    }

    /// The node the model was read from, unless a program changed the model
    /// since.
    pub(crate) fn root(&self) -> Option<&Node> {
        Self::decode(self.source.clone())
            .is_ok_and(|read| read == *self)
            .then_some(self.source.root())
    }

    fn decode(source: Source) -> Result<Self, LoadError> {
        let root = source.root();
        reject_duplicate_keys(root, "")?;
        let map = Cursor::new(root, String::new()).map()?;
        map.allow(&["schemas", "parser", "mapper", "resp", "limits"])?;
        Ok(Self {
            schemas: map
                .get("schemas")
                .map(|cursor| cursor.list(schema))
                .transpose()?
                .unwrap_or_default(),
            parser: map
                .get("parser")
                .map(|cursor| parser(&cursor.map()?, &[]))
                .transpose()?,
            mapper: map.get("mapper").map(mapper).transpose()?,
            resp: map.get("resp").map(resp).transpose()?,
            limits: map.get("limits").map(limits).transpose()?,
            source: source.clone(),
        })
    }
}

fn schema(cursor: Cursor<'_>) -> Result<SchemaEntry, LoadError> {
    let position = cursor.node.position;
    let map = cursor.map()?;
    map.allow(&["name", "version", "fields"])?;
    Ok(SchemaEntry {
        name: map.require("name")?.string()?,
        version: map.require("version")?.integer()?,
        fields: map.require("fields")?.list(field)?,
        position,
    })
}

fn field(cursor: Cursor<'_>) -> Result<FieldEntry, LoadError> {
    let position = cursor.node.position;
    let map = cursor.map()?;
    map.allow(&[
        "name",
        "type",
        "required",
        "deprecated",
        "list",
        "max_items",
    ])?;
    let ty = map.require("type")?;
    Ok(FieldEntry {
        name: map.require("name")?.string()?,
        ty: field_type(&ty)?,
        required: map.flag("required")?,
        deprecated: map.flag("deprecated")?,
        list: map.flag("list")?,
        max_items: map
            .get("max_items")
            .map(|max_items| max_items.integer())
            .transpose()?,
        position,
    })
}

fn field_type(cursor: &Cursor<'_>) -> Result<Type, LoadError> {
    let name = cursor.string()?;
    Ok(match name.as_str() {
        "string" => Type::String,
        "int" => Type::Int,
        "float" => Type::Float,
        "bool" => Type::Bool,
        "timestamp" => Type::Timestamp,
        "ip" => Type::Ip,
        _ => return Err(cursor.error(LoadErrorKind::UnknownFieldType(name))),
    })
}

fn parser(map: &MapReader<'_>, extra_keys: &[&str]) -> Result<ParserSection, LoadError> {
    let format = map.require("format")?;
    let name = format.string()?;
    let Some(format_keys) = built_in_keys(&BUILT_IN_FORMATS, &name) else {
        let format = FormatEntry::Custom {
            arguments: Arguments::from_map(
                map,
                &[&PARSER_KEYS[..], extra_keys].concat(),
                format.node.position,
            ),
            name,
        };
        return parser_section(map, format);
    };
    map.allow(&[&PARSER_KEYS[..], extra_keys, format_keys].concat())?;
    let format = match name.as_str() {
        "delimited" => FormatEntry::Delimited {
            delimiter: map.require("delimiter")?.character()?,
        },
        "regex" => FormatEntry::Regex {
            pattern: map.require("pattern")?.string()?,
        },
        "kv" => FormatEntry::Kv {
            pair_delimiter: map.require("pair_delimiter")?.character()?,
            key_value_delimiter: map.require("key_value_delimiter")?.character()?,
        },
        "text" => FormatEntry::Text,
        _ => FormatEntry::Json,
    };
    parser_section(map, format)
}

fn value_end(cursor: &Cursor<'_>) -> Result<ValueEnd, LoadError> {
    let name = cursor.string()?;
    Ok(match name.as_str() {
        "pair_delimiter" => ValueEnd::PairDelimiter,
        "next_key" => ValueEnd::NextKey,
        _ => return Err(cursor.error(LoadErrorKind::UnknownValueEnd(name))),
    })
}

fn parser_section(map: &MapReader<'_>, format: FormatEntry) -> Result<ParserSection, LoadError> {
    let (fields, field_positions) = map
        .get("fields")
        .map(located_string_map)
        .transpose()?
        .unwrap_or_default()
        .into_iter()
        .unzip();
    let texts = |key| {
        map.get(key)
            .map(|cursor| cursor.list(|item| item.string()))
            .transpose()
            .map(Option::unwrap_or_default)
    };
    let is_delimited = matches!(format, FormatEntry::Delimited { .. });
    let ignored = match format {
        FormatEntry::Json | FormatEntry::Kv { .. } => texts("ignored")?,
        _ => Vec::new(),
    };
    let value_end = match format {
        FormatEntry::Kv { .. } => map.get("value_end").as_ref().map(value_end).transpose()?,
        _ => None,
    };
    Ok(ParserSection {
        format,
        value_end: value_end.unwrap_or_default(),
        ignored,
        columns: if is_delimited {
            texts("columns")?
        } else {
            Vec::new()
        },
        header: is_delimited && map.flag("header")?,
        fields,
        field_positions,
        bodies: map
            .get("bodies")
            .map(|cursor| cursor.list(body))
            .transpose()?
            .unwrap_or_default(),
        empty_as_none: map.flag("empty_as_none")?,
        none_values: texts("none_values")?,
    })
}

fn body(cursor: Cursor<'_>) -> Result<BodyEntry, LoadError> {
    let map = cursor.map()?;
    Ok(BodyEntry {
        path: map.require("path")?.string()?,
        parser: parser(&map, &["path"])?,
    })
}

fn mapper(cursor: Cursor<'_>) -> Result<MapperSection, LoadError> {
    let map = cursor.map()?;
    map.allow(&["schema", "classifiers", "rules", "explicit_rules"])?;
    Ok(MapperSection {
        schema: schema_ref(map.require("schema")?)?,
        classifiers: map
            .get("classifiers")
            .map(|cursor| cursor.list(classifier))
            .transpose()?
            .unwrap_or_default(),
        rules: map
            .get("rules")
            .map(|cursor| cursor.list(rule))
            .transpose()?
            .unwrap_or_default(),
        explicit_rules: map.flag("explicit_rules")?,
    })
}

struct Positive(u32);

impl TryFrom<u64> for Positive {
    type Error = ();

    fn try_from(value: u64) -> Result<Self, ()> {
        match u32::try_from(value) {
            Ok(value) if value > 0 => Ok(Self(value)),
            _ => Err(()),
        }
    }
}

fn limits(cursor: Cursor<'_>) -> Result<LimitsSection, LoadError> {
    let map = cursor.map()?;
    map.allow(&[
        "regex_size_mib",
        "regex_size_kib",
        "regex_cache_mib",
        "classify_cache_mib",
        "backtrack_steps",
    ])?;
    map.at_most_one_of(&["regex_size_mib", "regex_size_kib"])?;
    let limit = |key| map.get(key).map(|cursor| cursor.integer()).transpose();
    Ok(LimitsSection {
        regex_size_mib: limit("regex_size_mib")?,
        regex_size_kib: (map.get("regex_size_kib"))
            .map(|cursor| cursor.integer::<Positive>())
            .transpose()?
            .map(|Positive(kib)| kib),
        regex_cache_mib: limit("regex_cache_mib")?,
        classify_cache_mib: limit("classify_cache_mib")?,
        backtrack_steps: limit("backtrack_steps")?,
    })
}

fn resp(cursor: Cursor<'_>) -> Result<RespSection, LoadError> {
    let map = cursor.map()?;
    map.allow(&["schema", "strict"])?;
    Ok(RespSection {
        schema: schema_ref(map.require("schema")?)?,
        strict: map.flag("strict")?,
    })
}

fn schema_ref(cursor: Cursor<'_>) -> Result<SchemaRef, LoadError> {
    let position = cursor.node.position;
    let map = cursor.map()?;
    map.allow(&["name", "version"])?;
    Ok(SchemaRef {
        name: map.require("name")?.string()?,
        version: map.require("version")?.integer()?,
        position,
    })
}

fn source(map: &MapReader<'_>, keys: &[&'static str]) -> Result<LocatedSource, LoadError> {
    Ok(match map.one_of(keys)? {
        ("from", cursor) => (
            SourceEntry::From(cursor.string()?),
            vec![cursor.node.position],
        ),
        ("coalesce", cursor) => {
            let (names, positions) = cursor.list(located_string)?.into_iter().unzip();
            (SourceEntry::Coalesce(names), positions)
        }
        ("template", cursor) => (
            SourceEntry::Template(cursor.string()?),
            vec![cursor.node.position],
        ),
        ("candidates", cursor) => (SourceEntry::Candidates(cursor.list(candidate)?), Vec::new()),
        ("expr", cursor) => (
            SourceEntry::Expression(cursor.string()?),
            vec![cursor.node.position],
        ),
        (_, cursor) => (SourceEntry::Constant(cursor.string()?), Vec::new()),
    })
}

fn candidate(cursor: Cursor<'_>) -> Result<CandidateEntry, LoadError> {
    let map = cursor.map()?;
    map.allow(&["from", "template", "via"])?;
    let (source, source_positions) = source(&map, &["from", "template"])?;
    Ok(CandidateEntry {
        source,
        source_positions,
        via: map
            .get("via")
            .map(|cursor| cursor.list(op))
            .transpose()?
            .unwrap_or_default(),
    })
}

fn classifier(cursor: Cursor<'_>) -> Result<ClassifierEntry, LoadError> {
    let map = cursor.map()?;
    map.allow(&[
        "from", "coalesce", "template", "via", "fields", "rules", "default",
    ])?;
    let (source, source_positions) = source(&map, &["from", "coalesce", "template"])?;
    let fields = map.require("fields")?.list(located_string)?;
    let (fields, field_positions): (Vec<_>, Vec<_>) = fields.into_iter().unzip();
    let names: Vec<&str> = fields.iter().map(String::as_str).collect();
    let values = |cursor: Cursor<'_>| {
        let values = cursor.map()?;
        values.allow(&names)?;
        string_entries(&values)
    };
    Ok(ClassifierEntry {
        source,
        source_positions,
        via: map
            .get("via")
            .map(|cursor| cursor.list(op))
            .transpose()?
            .unwrap_or_default(),
        rules: map.require("rules")?.list(|item| {
            let rule = item.map()?;
            rule.allow(&["pattern", "when", "values"])?;
            let pattern = rule.get("pattern");
            let when = rule.get("when");
            if pattern.is_none() && when.is_none() {
                rule.one_of(&["pattern", "when"])?;
            }
            Ok(ClassifierRuleEntry {
                pattern: pattern.map(|cursor| cursor.string()).transpose()?,
                when: when.map(condition).transpose()?,
                values: values(rule.require("values")?)?,
            })
        })?,
        default: map
            .get("default")
            .map(values)
            .transpose()?
            .unwrap_or_default(),
        fields,
        field_positions,
    })
}

fn rule(cursor: Cursor<'_>) -> Result<RuleEntry, LoadError> {
    let map = cursor.map()?;
    map.allow(&[
        "target",
        "from",
        "coalesce",
        "constant",
        "template",
        "candidates",
        "expr",
        "fallback",
        "via",
        "default",
        "when",
    ])?;
    let (source, source_positions) = source(
        &map,
        &[
            "from",
            "coalesce",
            "constant",
            "template",
            "candidates",
            "expr",
        ],
    )?;
    map.at_most_one_of(&["candidates", "fallback"])?;
    map.at_most_one_of(&["expr", "fallback"])?;
    map.at_most_one_of(&["expr", "via"])?;
    let (fallback, fallback_position) = match map.get("fallback") {
        Some(cursor) => (Some(cursor.string()?), cursor.node.position),
        None => (None, None),
    };
    let target = map.require("target")?;
    Ok(RuleEntry {
        target: target.string()?,
        target_position: target.node.position,
        source,
        fallback,
        source_positions,
        fallback_position,
        via: map
            .get("via")
            .map(|cursor| cursor.list(op))
            .transpose()?
            .unwrap_or_default(),
        default: map
            .get("default")
            .map(|cursor| cursor.string())
            .transpose()?,
        when: map.get("when").map(condition).transpose()?,
    })
}

const TEST_KEYS: [&str; 8] = [
    "equals", "in", "matches", "exists", "gt", "gte", "lt", "lte",
];

fn condition(cursor: Cursor<'_>) -> Result<ConditionEntry, LoadError> {
    if let Ok(text) = cursor.string() {
        return Ok(ConditionEntry::Expression(text));
    }
    let map = cursor.map()?;
    map.allow(&[&["field", "via", "all", "any"], &TEST_KEYS[..]].concat())?;
    let (key, first) = map.one_of(&["field", "all", "any"])?;
    if key != "field" {
        map.at_most_one_of(&[&[key, "via"], &TEST_KEYS[..]].concat())?;
        let conditions = first.list(condition)?;
        return Ok(match key {
            "all" => ConditionEntry::All(conditions),
            _ => ConditionEntry::Any(conditions),
        });
    }
    let compare = |comparison, cursor: Cursor<'_>| {
        Ok(TestEntry::Compare {
            comparison,
            number: cursor.number()?,
        })
    };
    let test = match map.one_of(&TEST_KEYS)? {
        ("equals", cursor) => TestEntry::Equals(cursor.string()?),
        ("in", cursor) => TestEntry::In(cursor.list(|item| item.string())?),
        ("matches", cursor) => TestEntry::Matches(cursor.string()?),
        ("gt", cursor) => compare(Comparison::Greater, cursor)?,
        ("gte", cursor) => compare(Comparison::GreaterOrEqual, cursor)?,
        ("lt", cursor) => compare(Comparison::Less, cursor)?,
        ("lte", cursor) => compare(Comparison::LessOrEqual, cursor)?,
        (_, cursor) => {
            map.at_most_one_of(&["via", "exists"])?;
            TestEntry::Exists(cursor.bool()?)
        }
    };
    Ok(ConditionEntry::Test(FieldTestEntry {
        field: first.string()?,
        via: map
            .get("via")
            .map(|cursor| cursor.list(op))
            .transpose()?
            .unwrap_or_default(),
        field_position: first.node.position,
        test,
    }))
}

fn op(cursor: Cursor<'_>) -> Result<OpEntry, LoadError> {
    match &cursor.node.value {
        NodeValue::Scalar(Scalar::Plain(name) | Scalar::Text(name)) => {
            let empty = Node {
                value: NodeValue::Map(Vec::new()),
                position: cursor.node.position,
            };
            op_with_arguments(name, Cursor::new(&empty, key_path(&cursor.path, name)))
        }
        NodeValue::Map(_) => {
            let map = cursor.map()?;
            let mut entries = map.entries();
            match (entries.next(), entries.next()) {
                (Some((name, arguments)), None) => op_with_arguments(name, arguments),
                _ => Err(map.conflict()),
            }
        }
        _ => Err(cursor.error(LoadErrorKind::TypeMismatch(ValueKind::Op))),
    }
}

fn op_with_arguments(name: &str, cursor: Cursor<'_>) -> Result<OpEntry, LoadError> {
    let position = cursor.node.position;
    let map = cursor.map()?;
    let Some(keys) = built_in_keys(&BUILT_IN_OPS, name) else {
        return Ok(OpEntry::Custom {
            name: name.to_owned(),
            arguments: Arguments::from_map(&map, &[], position),
        });
    };
    map.allow(keys)?;
    Ok(match name {
        "split" => OpEntry::Split {
            separator: map.require("separator")?.character()?,
            index: map.get("index").map(|index| index.integer()).transpose()?,
        },
        "extract" => OpEntry::Extract {
            pattern: map.require("pattern")?.string()?,
        },
        "replace" => OpEntry::Replace {
            pattern: map.require("pattern")?.string()?,
            with: map.require("with")?.string()?,
        },
        "lookup" => {
            let unmatched = map.at_most_one_of(&["default", "keep_unmatched"])?;
            OpEntry::Lookup {
                table: string_map(map.require("table")?)?,
                default: match &unmatched {
                    Some(("default", value)) => Some(value.string()?),
                    _ => None,
                },
                keep_unmatched: match &unmatched {
                    Some(("keep_unmatched", value)) => value.bool()?,
                    _ => false,
                },
            }
        }
        "timestamp" => OpEntry::Timestamp {
            formats: map.require("formats")?.list(|item| item.string())?,
            year: map.get("year").map(|year| year.integer()).transpose()?,
            offset: map
                .get("offset")
                .map(|offset| offset.string())
                .transpose()?,
            time_zone: map
                .get("time_zone")
                .map(|time_zone| time_zone.string())
                .transpose()?,
        },
        "classify" => OpEntry::Classify {
            rules: map.require("rules")?.list(|item| {
                let rule = item.map()?;
                rule.allow(&["pattern", "value"])?;
                Ok((
                    rule.require("pattern")?.string()?,
                    rule.require("value")?.string()?,
                ))
            })?,
            default: map
                .get("default")
                .map(|default| default.string())
                .transpose()?,
        },
        "trim" => OpEntry::Trim,
        "lowercase" => OpEntry::Lowercase,
        "uppercase" => OpEntry::Uppercase,
        _ => OpEntry::EmptyAsNone,
    })
}

fn string_map(cursor: Cursor<'_>) -> Result<Vec<(String, String)>, LoadError> {
    string_entries(&cursor.map()?)
}

fn string_entries(map: &MapReader<'_>) -> Result<Vec<(String, String)>, LoadError> {
    map.entries()
        .map(|(key, value)| Ok((key.to_owned(), value.string()?)))
        .collect()
}

type Located<T> = (T, Option<Position>);
type LocatedSource = (SourceEntry, Vec<Option<Position>>);

fn located_string_map(cursor: Cursor<'_>) -> Result<Vec<Located<(String, String)>>, LoadError> {
    cursor
        .map()?
        .entries()
        .map(|(key, value)| Ok(((key.to_owned(), value.string()?), value.node.position)))
        .collect()
}

fn located_string(cursor: Cursor<'_>) -> Result<Located<String>, LoadError> {
    Ok((cursor.string()?, cursor.node.position))
}
