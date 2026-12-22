use moldette_core::{BacktrackRegex, FieldRecord, RegexLimits, Spans, SpecError};
use regex::Regex;

use crate::op::{Pattern, compile, invalid_argument};
use crate::recorder::Recorder;

/// A test on one source field that decides whether a rule applies, added to
/// the rule with [`Rule::when`](crate::Rule::when) (#309).
///
/// A test on the text of the field does not hold for a record without the
/// field, nor for a field that holds a list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Condition {
    field: String,
    test: Test,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Test {
    Equals(String),
    OneOf(Vec<String>),
    Matches(String),
    Exists(bool),
}

impl Condition {
    /// Holds when the text of `field` is `text`.
    pub fn equals(field: impl Into<String>, text: impl Into<String>) -> Self {
        Self::new(field, Test::Equals(text.into()))
    }

    /// Holds when the text of `field` is one of `texts`. The build fails when
    /// `texts` is empty.
    pub fn one_of(
        field: impl Into<String>,
        texts: impl IntoIterator<Item = impl Into<String>>,
    ) -> Self {
        Self::new(
            field,
            Test::OneOf(texts.into_iter().map(Into::into).collect()),
        )
    }

    /// Holds when `pattern` matches anywhere in the text of `field`. The
    /// build fails when `pattern` is not a valid regular expression.
    pub fn matches(field: impl Into<String>, pattern: impl Into<String>) -> Self {
        Self::new(field, Test::Matches(pattern.into()))
    }

    /// Holds when `field` is in the record, as a text or as a list.
    pub fn exists(field: impl Into<String>) -> Self {
        Self::new(field, Test::Exists(true))
    }

    /// Holds when `field` is not in the record.
    pub fn absent(field: impl Into<String>) -> Self {
        Self::new(field, Test::Exists(false))
    }

    fn new(field: impl Into<String>, test: Test) -> Self {
        Self {
            field: field.into(),
            test,
        }
    }

    pub(crate) fn compile(&self, limits: &RegexLimits) -> Result<CompiledCondition, SpecError> {
        let test = match &self.test {
            Test::Equals(text) => CompiledTest::Equals(text.clone()),
            Test::OneOf(texts) if texts.is_empty() => {
                return Err(invalid_argument("when.in", ""));
            }
            Test::OneOf(texts) => CompiledTest::OneOf(texts.clone()),
            Test::Matches(pattern) => match compile(pattern, "when.matches", limits)? {
                Pattern::Linear(regex) => CompiledTest::Matches(regex),
                Pattern::Backtracking(regex) => CompiledTest::Backtracking {
                    regex,
                    steps: limits.backtrack_steps,
                },
            },
            Test::Exists(expected) => CompiledTest::Exists(*expected),
        };
        Ok(CompiledCondition {
            field: self.field.clone(),
            test,
        })
    }
}

#[derive(Debug, Clone)]
pub(crate) struct CompiledCondition {
    field: String,
    test: CompiledTest,
}

#[derive(Debug, Clone)]
enum CompiledTest {
    Equals(String),
    OneOf(Vec<String>),
    Matches(Regex),
    Backtracking { regex: BacktrackRegex, steps: u64 },
    Exists(bool),
}

impl CompiledCondition {
    pub(crate) fn holds<'a, R: Recorder<'a>>(
        &'a self,
        record: &FieldRecord<'a>,
        recorder: &mut R,
    ) -> bool {
        let text = record.get_cow(&self.field);
        let holds = match (&self.test, text) {
            (CompiledTest::Exists(expected), text) => {
                (text.is_some() || record.get_list(&self.field).is_some()) == *expected
            }
            (_, None) => false,
            (CompiledTest::Equals(expected), Some(text)) => text == expected,
            (CompiledTest::OneOf(expected), Some(text)) => {
                expected.iter().any(|expected| text == expected)
            }
            (CompiledTest::Matches(regex), Some(text)) => regex.is_match(text),
            (CompiledTest::Backtracking { regex, steps }, Some(text)) => {
                let mut steps = *steps;
                regex
                    .find_at(text, 0, &mut Spans::default(), &mut steps)
                    .unwrap_or(false)
            }
        };
        recorder.condition(&self.field, text, holds);
        holds
    }
}
