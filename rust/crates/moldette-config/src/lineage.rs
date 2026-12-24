use moldette_core::template_fields;
use moldette_expr::ExpressionReads;

use crate::fields::{ConditionPart, condition_parts};
use crate::model::{
    CandidateEntry, ClassifierEntry, ConditionEntry, Config, FormatEntry, OpEntry, ParserSection,
    RuleEntry, SourceEntry, TestEntry,
};

/// Where each field of the mapper's output schema comes from, computed from
/// the configuration model when the specs are built (#4, #14).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Lineage {
    schema: String,
    version: u32,
    classifiers: Vec<LineageClassifier>,
    fields: Vec<LineageField>,
}

impl Lineage {
    pub fn schema(&self) -> &str {
        &self.schema
    }

    pub fn version(&self) -> u32 {
        self.version
    }

    /// The classifiers of the mapper section in declared order (#320).
    pub fn classifiers(&self) -> &[LineageClassifier] {
        &self.classifiers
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

/// The fields a classifier gives, the parser fields it reads for its text in
/// the order they are tried, the names of the ops applied to it and the parser
/// fields the conditions of its rules test (#320).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LineageClassifier {
    fields: Vec<String>,
    source: LineageSource,
    reads: Vec<LineageRead>,
    ops: Vec<String>,
    tested: Vec<LineageRead>,
}

impl LineageClassifier {
    pub fn fields(&self) -> &[String] {
        &self.fields
    }

    pub fn source(&self) -> &LineageSource {
        &self.source
    }

    pub fn reads(&self) -> &[LineageRead] {
        &self.reads
    }

    pub fn ops(&self) -> &[String] {
        &self.ops
    }

    /// Each field once, in the order the rules test them.
    pub fn tested(&self) -> &[LineageRead] {
        &self.tested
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

    /// The fields of `from`, `coalesce`, `template`, `expr` or the `candidates`, or
    /// the field of the same name, followed by the `fallback`.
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

/// The condition of a rule: a test on a parser field, `all` or `any` with
/// the conditions they hold (#309, #318), or an expression (#341).
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum LineageCondition {
    Test(LineageTest),
    All(Vec<LineageCondition>),
    Any(Vec<LineageCondition>),
    Expression(LineageExpression),
}

/// An expression in a condition and the parser fields it reads (#341).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LineageExpression {
    text: String,
    reads: Vec<LineageRead>,
}

impl LineageExpression {
    pub fn text(&self) -> &str {
        &self.text
    }

    /// Each field once, in the order of the text.
    pub fn reads(&self) -> &[LineageRead] {
        &self.reads
    }
}

/// A parser field that a condition tests, the names of the ops applied to its
/// text and the test.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LineageTest {
    field: String,
    ops: Vec<String>,
    test: TestEntry,
    classifier: Option<usize>,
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

    /// The classifier that gives the field, as [`LineageRead::classifier`]
    /// gives it.
    pub fn classifier(&self) -> Option<usize> {
        self.classifier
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
    /// The `candidates` in the order they are tried (#331).
    Candidates(Vec<LineageCandidate>),
    /// The text of `expr`, which reads the parser fields it names (#341).
    Expression(String),
    /// No rule, so the parser field of the same name is read.
    SameName,
    /// No rule and `explicit_rules`, so the field is always absent.
    Absent,
}

/// One of the `candidates` of a rule: its source, the parser fields it reads
/// and the names of its own ops, which run before those of the rule (#331).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LineageCandidate {
    source: LineageSource,
    reads: Vec<LineageRead>,
    ops: Vec<String>,
}

impl LineageCandidate {
    pub fn source(&self) -> &LineageSource {
        &self.source
    }

    pub fn reads(&self) -> &[LineageRead] {
        &self.reads
    }

    pub fn ops(&self) -> &[String] {
        &self.ops
    }
}

/// One field read for an output field or a classifier.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LineageRead {
    field: String,
    fallback: bool,
    classifier: Option<usize>,
    origin: Vec<LineagePath>,
}

impl LineageRead {
    pub fn field(&self) -> &str {
        &self.field
    }

    pub fn is_fallback(&self) -> bool {
        self.fallback
    }

    /// The position in [`Lineage::classifiers`] of the classifier that gives
    /// the field, or `None` for a field of the parser (#320).
    pub fn classifier(&self) -> Option<usize> {
        self.classifier
    }

    /// The paths that lead from the raw record to the field: the path of
    /// each enclosing body, then the field path. Empty when a classifier gives
    /// the field, and when the parser section is absent or declares no such
    /// field.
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

type Origins<'c> = Vec<(&'c str, Origin)>;

#[derive(Clone, Default)]
struct Origin {
    classifier: Option<usize>,
    paths: Vec<LineagePath>,
}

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
        let parsed = self
            .parser
            .as_ref()
            .map(|parser| parser_origins(parser, &[]))
            .unwrap_or_default();
        let classified = section.classifiers.iter().enumerate();
        let mut origins: Origins<'_> = classified
            .flat_map(|(i, entry)| {
                let origin = Origin {
                    classifier: Some(i),
                    paths: Vec::new(),
                };
                (entry.fields.iter()).map(move |name| (name.as_str(), origin.clone()))
            })
            .collect();
        origins.extend(parsed.iter().cloned());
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
            classifiers: (section.classifiers.iter())
                .map(|entry| classifier_lineage(entry, &parsed))
                .collect(),
            fields,
        })
    }
}

fn parser_origins<'c>(section: &'c ParserSection, enclosing: &[LineagePath]) -> Origins<'c> {
    let format = format_name(&section.format);
    let origin = |path: &str| {
        let mut paths = enclosing.to_vec();
        paths.push(LineagePath {
            format: format.to_owned(),
            path: path.to_owned(),
        });
        paths
    };
    let mut origins: Origins<'c> = section
        .fields
        .iter()
        .map(|(name, path)| {
            let origin = Origin {
                classifier: None,
                paths: origin(path),
            };
            (name.as_str(), origin)
        })
        .collect();
    for body in &section.bodies {
        origins.extend(parser_origins(&body.parser, &origin(&body.path)));
    }
    origins
}

/// The source and the fields it reads.
fn source_lineage(
    source: &SourceEntry,
    origins: &Origins<'_>,
) -> (LineageSource, Vec<LineageRead>) {
    let read = |name: &String| read(name, false, origins);
    match source {
        SourceEntry::From(name) => (LineageSource::From, vec![read(name)]),
        SourceEntry::Coalesce(names) => {
            let reads = names.iter().map(read).collect();
            (LineageSource::Coalesce, reads)
        }
        SourceEntry::Constant(value) => (LineageSource::Constant(value.clone()), Vec::new()),
        SourceEntry::Template(template) => {
            let mut fields: Vec<String> = Vec::new();
            for name in template_fields(template).unwrap_or_default() {
                if !fields.iter().any(|field| field == name) {
                    fields.push(name.to_owned());
                }
            }
            let reads = fields.iter().map(read).collect();
            (LineageSource::Template(template.clone()), reads)
        }
        SourceEntry::Candidates(candidates) => {
            let candidates: Vec<_> = (candidates.iter())
                .map(|entry| candidate_lineage(entry, origins))
                .collect();
            let reads = candidates.iter().flat_map(|candidate| &candidate.reads);
            let reads = reads.cloned().collect();
            (LineageSource::Candidates(candidates), reads)
        }
        SourceEntry::Expression(text) => (
            LineageSource::Expression(text.clone()),
            expression_reads(text, origins),
        ),
    }
}

fn expression_reads(text: &str, origins: &Origins<'_>) -> Vec<LineageRead> {
    let reads = ExpressionReads::of(text).unwrap_or_default();
    (reads.fields().iter())
        .map(|name| read(name, false, origins))
        .collect()
}

fn candidate_lineage(entry: &CandidateEntry, origins: &Origins<'_>) -> LineageCandidate {
    let (source, reads) = source_lineage(&entry.source, origins);
    LineageCandidate {
        source,
        reads,
        ops: entry.via.iter().map(|op| op_name(op).to_owned()).collect(),
    }
}

fn classifier_lineage(entry: &ClassifierEntry, parsed: &Origins<'_>) -> LineageClassifier {
    let (source, reads) = source_lineage(&entry.source, parsed);
    let mut tested: Vec<LineageRead> = Vec::new();
    for when in entry.rules.iter().filter_map(|rule| rule.when.as_ref()) {
        for (_, part) in condition_parts(when, "") {
            let reads = match part {
                ConditionPart::Test(test) => vec![read(&test.field, false, parsed)],
                ConditionPart::Expression(text) => expression_reads(text, parsed),
            };
            for read in reads {
                if !tested.iter().any(|known| known.field == read.field) {
                    tested.push(read);
                }
            }
        }
    }
    LineageClassifier {
        fields: entry.fields.clone(),
        source,
        reads,
        ops: entry.via.iter().map(|op| op_name(op).to_owned()).collect(),
        tested,
    }
}

fn rule_lineage(rule: &RuleEntry, origins: &Origins<'_>) -> LineageField {
    let (source, mut reads) = source_lineage(&rule.source, origins);
    reads.extend(rule.fallback.iter().map(|name| read(name, true, origins)));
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
        ConditionEntry::Test(tested) => {
            let origin = origin(&tested.field, origins);
            LineageCondition::Test(LineageTest {
                field: tested.field.clone(),
                ops: tested.via.iter().map(|op| op_name(op).to_owned()).collect(),
                test: tested.test.clone(),
                classifier: origin.classifier,
                origin: origin.paths,
            })
        }
        ConditionEntry::All(conditions) => LineageCondition::All(list(conditions)),
        ConditionEntry::Any(conditions) => LineageCondition::Any(list(conditions)),
        ConditionEntry::Expression(text) => LineageCondition::Expression(LineageExpression {
            text: text.clone(),
            reads: expression_reads(text, origins),
        }),
    }
}

fn read(field: &str, fallback: bool, origins: &Origins<'_>) -> LineageRead {
    let origin = origin(field, origins);
    LineageRead {
        field: field.to_owned(),
        fallback,
        classifier: origin.classifier,
        origin: origin.paths,
    }
}

fn origin(field: &str, origins: &Origins<'_>) -> Origin {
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
        FormatEntry::Text => "text",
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
