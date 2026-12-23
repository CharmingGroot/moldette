use std::slice;

use moldette_core::template_fields;

use crate::model::{
    ConditionEntry, Config, FormatEntry, OpEntry, ParserSection, RuleEntry, SourceEntry, TestEntry,
};

/// Where each field of the mapper's output schema comes from, computed from
/// the configuration model when the specs are built (#4, #14).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Lineage {
    schema: String,
    version: u32,
    fields: Vec<LineageField>,
}

impl Lineage {
    pub fn schema(&self) -> &str {
        &self.schema
    }

    pub fn version(&self) -> u32 {
        self.version
    }

    /// Fields in output schema order. A field with several rules has one
    /// entry for each, in the order they are tried (#309).
    pub fn fields(&self) -> &[LineageField] {
        &self.fields
    }

    /// The first entry of the field `name`.
    pub fn field(&self, name: &str) -> Option<&LineageField> {
        self.fields.iter().find(|field| field.name == name)
    }
}

/// The source of one output field, the parser fields it reads in the order
/// they are tried and the names of the ops applied to each of them, for one
/// rule of the field.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LineageField {
    name: String,
    source: LineageSource,
    reads: Vec<LineageRead>,
    ops: Vec<String>,
    default: Option<String>,
    when: Option<LineageCondition>,
}

impl LineageField {
    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn source(&self) -> &LineageSource {
        &self.source
    }

    /// The fields of `from` or `coalesce`, or the field of the same name,
    /// followed by the `fallback`.
    pub fn reads(&self) -> &[LineageRead] {
        &self.reads
    }

    /// The op names of `via`, which the build checks against the names the
    /// ops report.
    pub fn ops(&self) -> &[String] {
        &self.ops
    }

    /// The value taken when none of the reads finds text (#95).
    pub fn default(&self) -> Option<&str> {
        self.default.as_deref()
    }

    /// The condition under which the rule applies (#309).
    pub fn when(&self) -> Option<&LineageCondition> {
        self.when.as_ref()
    }
}

/// The condition of a rule: a test on a parser field, or `all` or `any` with
/// the conditions they hold (#309, #318).
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum LineageCondition {
    Test(LineageTest),
    All(Vec<LineageCondition>),
    Any(Vec<LineageCondition>),
}

/// A parser field that a condition tests, the names of the ops applied to its
/// text and the test.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LineageTest {
    field: String,
    ops: Vec<String>,
    test: TestEntry,
    origin: Vec<LineagePath>,
}

impl LineageTest {
    pub fn field(&self) -> &str {
        &self.field
    }

    pub fn ops(&self) -> &[String] {
        &self.ops
    }

    pub fn test(&self) -> &TestEntry {
        &self.test
    }

    /// The paths that lead from the raw record to the field, as
    /// [`LineageRead::origin`] gives them.
    pub fn origin(&self) -> &[LineagePath] {
        &self.origin
    }
}

/// How an output field takes its value.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum LineageSource {
    From,
    Coalesce,
    /// The value of `constant`, which reads no record.
    Constant(String),
    /// The value of `template`, which reads the parser fields it names
    /// (#209).
    Template(String),
    /// No rule, so the parser field of the same name is read.
    SameName,
    /// No rule and `explicit_rules`, so the field is always absent.
    Absent,
}

/// One parser field read for an output field.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LineageRead {
    field: String,
    fallback: bool,
    origin: Vec<LineagePath>,
}

impl LineageRead {
    pub fn field(&self) -> &str {
        &self.field
    }

    pub fn is_fallback(&self) -> bool {
        self.fallback
    }

    /// The paths that lead from the raw record to the field: the path of
    /// each enclosing body, then the field path. Empty when the parser
    /// section is absent or declares no such field.
    pub fn origin(&self) -> &[LineagePath] {
        &self.origin
    }
}

/// A path in the notation of one parser format.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LineagePath {
    format: String,
    path: String,
}

impl LineagePath {
    /// `json`, `delimited`, `regex`, `kv` or the name of a caller-defined
    /// format.
    pub fn format(&self) -> &str {
        &self.format
    }

    /// A JSON Pointer, column index, capture group name, key or
    /// caller-defined path, as written in the configuration.
    pub fn path(&self) -> &str {
        &self.path
    }
}

type Origins<'c> = Vec<(&'c str, Vec<LineagePath>)>;

impl Config {
    /// The lineage of the mapper's output schema, computed from the model
    /// alone like [`Config::check`], without a [`Registry`](crate::Registry):
    /// caller-defined ops and formats appear by their configured names. The
    /// model is not validated; `None` without a mapper section or when it names
    /// an undefined schema (#66).
    pub fn lineage(&self) -> Option<Lineage> {
        let section = self.mapper.as_ref()?;
        let schema = self.schemas.iter().find(|entry| {
            entry.name == section.schema.name && entry.version == section.schema.version
        })?;
        let origins = self
            .parser
            .as_ref()
            .map(|parser| parser_origins(parser, &[]))
            .unwrap_or_default();
        let without_rule = |name: &str| {
            let (source, reads) = if section.explicit_rules {
                (LineageSource::Absent, Vec::new())
            } else {
                (LineageSource::SameName, vec![read(name, false, &origins)])
            };
            LineageField {
                name: name.to_owned(),
                source,
                reads,
                ops: Vec::new(),
                default: None,
                when: None,
            }
        };
        let fields = schema
            .fields
            .iter()
            .flat_map(|field| {
                let mut of_field: Vec<LineageField> = section
                    .rules
                    .iter()
                    .filter(|rule| rule.target == field.name)
                    .map(|rule| rule_lineage(rule, &origins))
                    .collect();
                if of_field.is_empty() {
                    of_field.push(without_rule(&field.name));
                }
                of_field
            })
            .collect();
        Some(Lineage {
            schema: schema.name.clone(),
            version: schema.version,
            fields,
        })
    }
}

fn parser_origins<'c>(section: &'c ParserSection, enclosing: &[LineagePath]) -> Origins<'c> {
    let format = format_name(&section.format);
    let origin = |path: &str| {
        let mut origin = enclosing.to_vec();
        origin.push(LineagePath {
            format: format.to_owned(),
            path: path.to_owned(),
        });
        origin
    };
    let mut origins: Origins<'c> = section
        .fields
        .iter()
        .map(|(name, path)| (name.as_str(), origin(path)))
        .collect();
    for body in &section.bodies {
        origins.extend(parser_origins(&body.parser, &origin(&body.path)));
    }
    origins
}

fn rule_lineage(rule: &RuleEntry, origins: &Origins<'_>) -> LineageField {
    let fields: Vec<String> = match &rule.source {
        SourceEntry::Template(template) => {
            let mut fields: Vec<String> = Vec::new();
            for name in template_fields(template).unwrap_or_default() {
                if !fields.iter().any(|field| field == name) {
                    fields.push(name.to_owned());
                }
            }
            fields
        }
        _ => Vec::new(),
    };
    let (source, primary) = match &rule.source {
        SourceEntry::From(name) => (LineageSource::From, slice::from_ref(name)),
        SourceEntry::Coalesce(names) => (LineageSource::Coalesce, names.as_slice()),
        SourceEntry::Constant(value) => (LineageSource::Constant(value.clone()), &[][..]),
        SourceEntry::Template(template) => {
            (LineageSource::Template(template.clone()), fields.as_slice())
        }
    };
    let reads = primary
        .iter()
        .map(|name| read(name, false, origins))
        .chain(rule.fallback.iter().map(|name| read(name, true, origins)))
        .collect();
    LineageField {
        name: rule.target.clone(),
        source,
        reads,
        ops: rule.via.iter().map(|op| op_name(op).to_owned()).collect(),
        default: rule.default.clone(),
        when: rule.when.as_ref().map(|when| condition(when, origins)),
    }
}

fn condition(when: &ConditionEntry, origins: &Origins<'_>) -> LineageCondition {
    let list = |conditions: &[ConditionEntry]| {
        conditions
            .iter()
            .map(|when| condition(when, origins))
            .collect()
    };
    match when {
        ConditionEntry::Test(tested) => LineageCondition::Test(LineageTest {
            field: tested.field.clone(),
            ops: tested.via.iter().map(|op| op_name(op).to_owned()).collect(),
            test: tested.test.clone(),
            origin: origin(&tested.field, origins),
        }),
        ConditionEntry::All(conditions) => LineageCondition::All(list(conditions)),
        ConditionEntry::Any(conditions) => LineageCondition::Any(list(conditions)),
    }
}

fn read(field: &str, fallback: bool, origins: &Origins<'_>) -> LineageRead {
    LineageRead {
        field: field.to_owned(),
        fallback,
        origin: origin(field, origins),
    }
}

fn origin(field: &str, origins: &Origins<'_>) -> Vec<LineagePath> {
    origins
        .iter()
        .find(|(name, _)| *name == field)
        .map(|(_, origin)| origin.clone())
        .unwrap_or_default()
}

fn format_name(format: &FormatEntry) -> &str {
    match format {
        FormatEntry::Json => "json",
        FormatEntry::Delimited { .. } => "delimited",
        FormatEntry::Regex { .. } => "regex",
        FormatEntry::Kv { .. } => "kv",
        FormatEntry::Custom { name, .. } => name,
    }
}

fn op_name(op: &OpEntry) -> &str {
    match op {
        OpEntry::Trim => "trim",
        OpEntry::Split { .. } => "split",
        OpEntry::Extract { .. } => "extract",
        OpEntry::Replace { .. } => "replace",
        OpEntry::Lookup { .. } => "lookup",
        OpEntry::Timestamp { .. } => "timestamp",
        OpEntry::Classify { .. } => "classify",
        OpEntry::EmptyAsNone => "empty_as_none",
        OpEntry::Lowercase => "lowercase",
        OpEntry::Uppercase => "uppercase",
        OpEntry::Custom { name, .. } => name,
    }
}
