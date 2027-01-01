use std::borrow::Cow;
use std::cmp::Ordering;

use moldette_core::{BacktrackRegex, Context, RegexLimits, Spans, SpecError};
use moldette_expr::Expression;
use regex::Regex;

use crate::expression::{CompiledExpression, Function};
use crate::kept::{Point, Text, apply_shared};
use crate::op::{CompiledOp, DeclaredOp, MapScratch, Pattern, compile, invalid_argument};
use crate::ops::{Ops, apply_ops};
use crate::recorder::Recorder;
use crate::shared::Site;
use crate::source::{Fields, Source};

/// A test on one source field, or several conditions, that decides whether a
/// rule applies, added to the rule with [`Rule::when`](crate::Rule::when)
/// (#309, #318).
///
/// A test on the text of the field does not hold for a record without the
/// field, nor for a field that holds a list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Condition(Kind);

#[derive(Debug, Clone, PartialEq, Eq)]
enum Kind {
    Test {
        field: String,
        via: Vec<DeclaredOp>,
        test: Test,
    },
    All(Vec<Condition>),
    Any(Vec<Condition>),
    Expression(String),
    /// Ops on a condition that tests no text, which fails the build.
    WithoutText,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Test {
    Equals(String),
    OneOf(Vec<String>),
    Matches(String),
    Exists(bool),
    Compare(Comparison, String),
}

/// How a number is compared with the one of a condition.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum Comparison {
    Greater,
    GreaterOrEqual,
    Less,
    LessOrEqual,
}

impl Comparison {
    /// The key of the comparison in a configuration: `gt`, `gte`, `lt` or
    /// `lte`.
    pub fn key(self) -> &'static str {
        match self {
            Self::Greater => "gt",
            Self::GreaterOrEqual => "gte",
            Self::Less => "lt",
            Self::LessOrEqual => "lte",
        }
    }

    fn holds(self, ordering: Ordering) -> bool {
        match self {
            Self::Greater => ordering.is_gt(),
            Self::GreaterOrEqual => ordering.is_ge(),
            Self::Less => ordering.is_lt(),
            Self::LessOrEqual => ordering.is_le(),
        }
    }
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

    /// Holds when the text of `field` is a number that compares with `number`
    /// as `comparison` says, such as greater than it. A number is a text a
    /// field of the type `float` takes; two integers are compared exactly. The
    /// build fails when `number` is not one (#318).
    pub fn compare(
        field: impl Into<String>,
        comparison: Comparison,
        number: impl Into<String>,
    ) -> Self {
        Self::new(field, Test::Compare(comparison, number.into()))
    }

    /// Holds when each of `conditions` does; the first that does not ends the
    /// tests. The build fails when `conditions` is empty (#318).
    pub fn all(conditions: impl IntoIterator<Item = Condition>) -> Self {
        Self(Kind::All(conditions.into_iter().collect()))
    }

    /// Holds when one of `conditions` does, which ends the tests. The build
    /// fails when `conditions` is empty (#318).
    pub fn any(conditions: impl IntoIterator<Item = Condition>) -> Self {
        Self(Kind::Any(conditions.into_iter().collect()))
    }

    /// Holds when the expression `text`, such as `float(total) > 100`, gives
    /// `true`, and not when it gives no value. The build fails when it is not a
    /// valid expression of the type `bool` (#341).
    pub fn expression(text: impl Into<String>) -> Self {
        Self(Kind::Expression(text.into()))
    }

    fn new(field: impl Into<String>, test: Test) -> Self {
        Self(Kind::Test {
            field: field.into(),
            via: Vec::new(),
            test,
        })
    }

    /// Tests the text of the field after `ops`, such as the number that
    /// `extract` takes from it. A test does not hold when an op gives no
    /// value. The build fails for a condition that does not test a text and
    /// for a `split_all` (#318).
    pub fn with_ops(self, ops: Ops) -> Self {
        match self.0 {
            Kind::Test { field, test, .. } if !matches!(test, Test::Exists(_)) => {
                Self(Kind::Test {
                    field,
                    via: ops.into_declared(),
                    test,
                })
            }
            _ => Self(Kind::WithoutText),
        }
    }

    pub(crate) fn compile(&self, limits: &RegexLimits) -> Result<CompiledCondition, SpecError> {
        let list = |name: &str, conditions: &[Condition]| {
            if conditions.is_empty() {
                return Err(invalid_argument(name, ""));
            }
            conditions
                .iter()
                .map(|condition| condition.compile(limits))
                .collect::<Result<Vec<_>, _>>()
        };
        Ok(match &self.0 {
            Kind::WithoutText => return Err(invalid_argument("when.via", "")),
            Kind::Test { field, via, test } => {
                if via.iter().any(|op| matches!(op, DeclaredOp::SplitAll(_))) {
                    return Err(invalid_argument("split.index", ""));
                }
                CompiledCondition::Test {
                    field: field.clone(),
                    via: via
                        .iter()
                        .map(|op| op.compile(limits))
                        .collect::<Result<_, _>>()?,
                    points: Vec::new(),
                    test: test.compile(limits)?,
                }
            }
            Kind::All(conditions) => CompiledCondition::All(list("when.all", conditions)?),
            Kind::Any(conditions) => CompiledCondition::Any(list("when.any", conditions)?),
            Kind::Expression(text) => CompiledCondition::Expression(Box::new(
                CompiledExpression::for_condition(text, limits)?,
            )),
        })
    }
}

impl Test {
    fn compile(&self, limits: &RegexLimits) -> Result<CompiledTest, SpecError> {
        Ok(match self {
            Self::Equals(text) => CompiledTest::Equals(text.clone()),
            Self::OneOf(texts) if texts.is_empty() => {
                return Err(invalid_argument("when.in", ""));
            }
            Self::OneOf(texts) => CompiledTest::OneOf(texts.clone()),
            Self::Matches(pattern) => match compile(pattern, "when.matches", limits)? {
                Pattern::Linear(regex) => CompiledTest::Matches(regex),
                Pattern::Backtracking(regex) => CompiledTest::Backtracking {
                    regex,
                    steps: limits.backtrack_steps,
                },
            },
            Self::Exists(expected) => CompiledTest::Exists(*expected),
            Self::Compare(comparison, text) => match Number::parse(text) {
                Some(number) => CompiledTest::Compare(*comparison, number),
                None => {
                    let name = format!("when.{}", comparison.key());
                    return Err(invalid_argument(&name, text));
                }
            },
        })
    }
}

#[derive(Debug, Clone)]
pub(crate) enum CompiledCondition {
    Test {
        field: String,
        via: Vec<CompiledOp>,
        points: Vec<Point>,
        test: CompiledTest,
    },
    All(Vec<CompiledCondition>),
    Any(Vec<CompiledCondition>),
    Expression(Box<CompiledExpression>),
}

#[derive(Debug, Clone)]
pub(crate) enum CompiledTest {
    Equals(String),
    OneOf(Vec<String>),
    Matches(Regex),
    Backtracking { regex: BacktrackRegex, steps: u64 },
    Exists(bool),
    Compare(Comparison, Number),
}

/// A number as the types `int` and `float` read it.
#[derive(Debug, Clone, Copy)]
pub(crate) enum Number {
    Int(i64),
    Float(f64),
}

impl Number {
    fn parse(text: &str) -> Option<Self> {
        if let Ok(int) = text.parse() {
            return Some(Self::Int(int));
        }
        text.parse()
            .ok()
            .filter(|float: &f64| float.is_finite())
            .map(Self::Float)
    }

    fn compare(self, other: Self) -> Option<Ordering> {
        match (self, other) {
            (Self::Int(a), Self::Int(b)) => Some(a.cmp(&b)),
            (Self::Int(a), Self::Float(b)) => (a as f64).partial_cmp(&b),
            (Self::Float(a), Self::Int(b)) => a.partial_cmp(&(b as f64)),
            (Self::Float(a), Self::Float(b)) => a.partial_cmp(&b),
        }
    }
}

impl CompiledCondition {
    pub(crate) fn expressions_mut<'e>(
        &'e mut self,
        expressions: &mut Vec<&'e mut Expression<Function>>,
    ) {
        match self {
            Self::Test { .. } => {}
            Self::All(conditions) | Self::Any(conditions) => {
                for condition in conditions {
                    condition.expressions_mut(expressions);
                }
            }
            Self::Expression(expression) => expressions.push(expression.declared_mut()),
        }
    }

    /// The tests that run ops, for [`share_ops`](crate::shared::share_ops).
    /// `declared` is the condition this one is compiled from.
    pub(crate) fn sites<'s>(&'s mut self, declared: &'s Condition, sites: &mut Vec<Site<'s>>) {
        match (self, &declared.0) {
            (Self::Test { field, points, .. }, Kind::Test { via, .. }) => {
                let source = Cow::Owned(Source::Field(field.clone()));
                sites.push(Site::new(source, via, points));
            }
            (Self::All(conditions), Kind::All(declared))
            | (Self::Any(conditions), Kind::Any(declared)) => {
                for (condition, declared) in conditions.iter_mut().zip(declared) {
                    condition.sites(declared, sites);
                }
            }
            _ => {}
        }
    }

    pub(crate) fn ops_mut(&mut self) -> Box<dyn Iterator<Item = &mut CompiledOp> + '_> {
        match self {
            Self::Test { via, .. } => Box::new(via.iter_mut()),
            Self::All(conditions) | Self::Any(conditions) => {
                Box::new(conditions.iter_mut().flat_map(Self::ops_mut))
            }
            Self::Expression(expression) => Box::new(expression.ops_mut()),
        }
    }

    pub(crate) fn ops(&self) -> Box<dyn Iterator<Item = &CompiledOp> + '_> {
        match self {
            Self::Test { via, .. } => Box::new(via.iter()),
            Self::All(conditions) | Self::Any(conditions) => {
                Box::new(conditions.iter().flat_map(Self::ops))
            }
            Self::Expression(expression) => Box::new(expression.ops()),
        }
    }

    /// Tests the condition of the rule at `rule` among those of its field.
    pub(crate) fn holds<'a, R: Recorder<'a>>(
        &'a self,
        rule: usize,
        fields: Fields<'_, 'a>,
        context: &Context,
        recorder: &mut R,
        scratch: &mut MapScratch,
    ) -> bool {
        let mut each =
            |condition: &'a Self| condition.holds(rule, fields, context, recorder, scratch);
        let (field, via, points, test) = match self {
            Self::All(conditions) => return conditions.iter().all(each),
            Self::Any(conditions) => return conditions.iter().any(&mut each),
            Self::Expression(expression) => {
                return expression.holds(rule, fields, context, recorder, scratch);
            }
            Self::Test {
                field,
                via,
                points,
                test,
            } => (field, via, points, test),
        };
        let text = fields.text(field);
        recorder.condition(rule, field, text);
        let holds = match (test, text) {
            (CompiledTest::Exists(expected), text) => {
                (text.is_some() || fields.list(field).is_some()) == *expected
            }
            (_, None) => false,
            (_, Some(text)) if via.is_empty() => test.holds(text),
            (_, Some(text)) => match fields.kept().filter(|_| !points.is_empty()) {
                Some(kept) => {
                    let text = Text::field(text);
                    apply_shared(points, via, text, kept, context, scratch)
                        .is_ok_and(|text| test.holds(&text))
                }
                None => apply_ops(via, text.clone(), context, recorder, scratch)
                    .is_ok_and(|text| test.holds(&text)),
            },
        };
        recorder.tested(holds);
        holds
    }
}

impl CompiledTest {
    /// Whether the test holds for the text of a field that is in the record.
    fn holds(&self, text: &str) -> bool {
        match self {
            Self::Equals(expected) => text == expected,
            Self::OneOf(expected) => expected.iter().any(|expected| text == expected),
            Self::Matches(regex) => regex.is_match(text),
            Self::Backtracking { regex, steps } => {
                let mut steps = *steps;
                regex
                    .find_at(text, 0, &mut Spans::default(), &mut steps)
                    .unwrap_or(false)
            }
            Self::Exists(expected) => *expected,
            Self::Compare(comparison, number) => Number::parse(text)
                .and_then(|text| text.compare(*number))
                .is_some_and(|ordering| comparison.holds(ordering)),
        }
    }
}
