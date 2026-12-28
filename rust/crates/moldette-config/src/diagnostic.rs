use std::fmt;

use crate::position::{Position, write_located};

/// The diagnostics of [`Config::check`](crate::Config::check), in the order
/// of the sections `schemas`, `parser`, `mapper` and `resp`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Report {
    diagnostics: Vec<Diagnostic>,
}

impl Report {
    pub(crate) fn new(diagnostics: Vec<Diagnostic>) -> Self {
        Self { diagnostics }
    }

    pub fn diagnostics(&self) -> &[Diagnostic] {
        &self.diagnostics
    }

    pub fn has_errors(&self) -> bool {
        self.first_error().is_some()
    }

    pub(crate) fn first_error(&self) -> Option<&Diagnostic> {
        self.diagnostics
            .iter()
            .find(|diagnostic| diagnostic.severity() == Severity::Error)
    }
}

/// A problem between sections or in the mapper section, with the key path
/// and, for YAML, the position of the node it concerns.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Diagnostic {
    kind: DiagnosticKind,
    path: String,
    position: Option<Position>,
}

impl Diagnostic {
    pub(crate) fn new(kind: DiagnosticKind, path: String, position: Option<Position>) -> Self {
        Self {
            kind,
            path,
            position,
        }
    }

    pub(crate) fn with_position(self, position: Option<Position>) -> Self {
        Self { position, ..self }
    }

    pub fn kind(&self) -> &DiagnosticKind {
        &self.kind
    }

    pub fn severity(&self) -> Severity {
        match self.kind {
            DiagnosticKind::UnknownSourceField(_)
            | DiagnosticKind::AbsentRequiredField(_)
            | DiagnosticKind::SchemaMismatch { .. }
            | DiagnosticKind::ListSourceOfScalarField { .. }
            | DiagnosticKind::SplitOfListSource { .. }
            | DiagnosticKind::ListSourceInTemplate { .. }
            | DiagnosticKind::ListSourceInCondition { .. }
            | DiagnosticKind::ListSourceInExpression { .. }
            | DiagnosticKind::ListSourceInClassifier(_)
            | DiagnosticKind::ClassifiedParserField(_) => Severity::Error,
            DiagnosticKind::AbsentField(_)
            | DiagnosticKind::UnreadField(_)
            | DiagnosticKind::DeprecatedField(_)
            | DiagnosticKind::YearWithoutCentury(_)
            | DiagnosticKind::UtcNameWithoutOffset(_)
            | DiagnosticKind::RepeatedRule { .. }
            | DiagnosticKind::RuleForEveryText(_)
            | DiagnosticKind::FieldBeforeFallback(_)
            | DiagnosticKind::ExistsOfEmptyColumn(_) => Severity::Warning,
        }
    }

    /// The key path of the node, such as `mapper.rules[0].coalesce[1]`.
    pub fn path(&self) -> &str {
        &self.path
    }

    pub fn position(&self) -> Option<Position> {
        self.position
    }
}

impl fmt::Display for Diagnostic {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write_located(f, &self.path, &self.kind, self.position)
    }
}

/// Whether a diagnostic fails [`Config::build`](crate::Config::build).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum Severity {
    Error,
    Warning,
}

/// What is wrong between sections or in the mapper section.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum DiagnosticKind {
    /// A rule, one of its `candidates`, a classifier or a `when` names a field
    /// that neither the parser outputs nor, for a rule of the mapper, a
    /// classifier gives. An error.
    UnknownSourceField(String),
    /// A required schema field has no rule and no parser field of the same
    /// name to read, so every record misses it. An error.
    AbsentRequiredField(String),
    /// An optional schema field has no rule and no parser field of the same
    /// name to read. A warning. Deprecated fields are reported as neither
    /// absent nor required.
    AbsentField(String),
    /// No rule reads the field of the parser or a classifier. A warning.
    UnreadField(String),
    /// A deprecated schema field is the target of a rule, or is mapped from
    /// the parser field of the same name. A warning.
    DeprecatedField(String),
    /// The resp section references another schema than the one the mapper
    /// section maps to, given here. An error.
    SchemaMismatch { name: String, version: u32 },
    /// A field that is not a list reads a parser field whose JSON path reads
    /// every element of an array (#150). An error.
    ListSourceOfScalarField { field: String, source: String },
    /// A rule splits into items with a `split` without `index` while it reads
    /// a parser field that already gives the items (#150). An error.
    SplitOfListSource { field: String, source: String },
    /// The `template` of a rule names a parser field whose JSON path reads
    /// every element of an array (#209). An error.
    ListSourceInTemplate { field: String, source: String },
    /// The `when` of a rule tests the text of a parser field whose JSON path
    /// reads every element of an array, which has no text (#309). An error.
    ListSourceInCondition { field: String, source: String },
    /// The `expr` of a rule reads the text of a parser field whose JSON path
    /// reads every element of an array outside `exists` (#341). An error.
    ListSourceInExpression { field: String, source: String },
    /// A classifier reads the text of a parser field whose JSON path reads
    /// every element of an array, or a condition in it tests the text (#320).
    /// An error.
    ListSourceInClassifier(String),
    /// A classifier gives a field that the parser outputs as well (#320). An
    /// error.
    ClassifiedParserField(String),
    /// A branch of the `timestamp` format reads the last two digits of a year
    /// without the century or the full year of the same calendar. A text that
    /// takes the branch gets no year from the digits (#289). A warning,
    /// reported with the key path of the format and without a position.
    YearWithoutCentury(String),
    /// A branch of the `timestamp` format has the word `Z`, `UTC` or `GMT` and
    /// reads no offset, and the op has a `time_zone` or an `offset` other than
    /// UTC. A text that takes the branch is read in that local time (#333). A
    /// warning, reported with the key path of the format and without a
    /// position.
    UtcNameWithoutOffset(String),
    /// A rule of a `classify` op or a classifier has the same `pattern` as the
    /// rule at the key path `earlier`, which has no `when` or the same one, so
    /// it never applies (#324). A warning.
    RepeatedRule { earlier: String },
    /// The pattern of a rule of a `classify` op or a classifier matches every
    /// text and the rule has no `when`, so no later rule with a pattern
    /// applies (#324). A warning.
    RuleForEveryText(String),
    /// The `expr` of this field, which is not a `string`, is `a ?? b` with a
    /// field before the last `??`. The text of the field is the value whenever
    /// the field is in the record, also when it does not convert (#341). A
    /// warning.
    FieldBeforeFallback(String),
    /// An `exists` tests a field of a `delimited` format that has neither
    /// `empty_as_none` nor `none_values`. An empty column is a text, so the
    /// test holds for it (#360). A warning.
    ExistsOfEmptyColumn(String),
}

impl fmt::Display for DiagnosticKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnknownSourceField(name) => write!(f, "the parser outputs no field `{name}`"),
            Self::AbsentRequiredField(name) => {
                write!(f, "required field `{name}` has no source in any record")
            }
            Self::AbsentField(name) => write!(f, "field `{name}` has no source in any record"),
            Self::UnreadField(name) => write!(f, "no rule reads field `{name}`"),
            Self::DeprecatedField(name) => write!(f, "deprecated field `{name}` is mapped"),
            Self::SchemaMismatch { name, version } => {
                write!(f, "the mapper maps to schema `{name}` version {version}")
            }
            Self::ListSourceOfScalarField { field, source } => write!(
                f,
                "field `{field}` is not a list but reads the list of parser field `{source}`"
            ),
            Self::SplitOfListSource { field, source } => write!(
                f,
                "field `{field}` splits parser field `{source}`, which already gives the items"
            ),
            Self::ListSourceInTemplate { field, source } => write!(
                f,
                "the template of field `{field}` names parser field `{source}`, which gives a list"
            ),
            Self::ListSourceInCondition { field, source } => write!(
                f,
                "the condition of field `{field}` tests the text of parser field `{source}`, which gives a list"
            ),
            Self::ListSourceInExpression { field, source } => write!(
                f,
                "the expression of field `{field}` reads the text of parser field `{source}`, which gives a list"
            ),
            Self::ListSourceInClassifier(source) => write!(
                f,
                "a classifier reads the text of parser field `{source}`, which gives a list"
            ),
            Self::ClassifiedParserField(name) => {
                write!(f, "the parser outputs a field `{name}` as well")
            }
            Self::YearWithoutCentury(format) => write!(
                f,
                "format `{format}` can read the last two digits of a year without its century, which are not used as a year"
            ),
            Self::UtcNameWithoutOffset(format) => write!(
                f,
                "format `{format}` has `Z`, `UTC` or `GMT` as text, which is read in the `time_zone` or `offset` of the op"
            ),
            Self::RepeatedRule { earlier } => {
                write!(f, "`{earlier}` always applies before this rule")
            }
            Self::RuleForEveryText(pattern) => write!(
                f,
                "later rules with a pattern never apply, as every text matches `{pattern}`"
            ),
            Self::FieldBeforeFallback(field) => write!(
                f,
                "a field before `??` in the expression of field `{field}` is taken also when its text does not convert; convert each side, as in `float(a) ?? float(b)`"
            ),
            Self::ExistsOfEmptyColumn(field) => write!(
                f,
                "`exists` holds for field `{field}` also when its column is empty; with `empty_as_none: true` in the parser, an empty column is absent"
            ),
        }
    }
}
