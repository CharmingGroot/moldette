use std::borrow::Cow;

use moldette_core::{
    BacktrackRegex, Context, ExpressionError, RegexLimits, Spans, SpecError, Timestamp, Type, Value,
};
use moldette_expr::{Environment, Expression, Library, Missing, TextFunction};
use regex::Regex;

use crate::coerce::{coerce, rfc3339_text, to_timestamp};
use crate::op::{CompiledOp, DeclaredOp, MapScratch, Pattern, TimestampDefaults, compile};
use crate::recorder::Recorder;
use crate::source::Fields;

/// The expression of a rule or a condition (#341).
#[derive(Debug, Clone)]
pub(crate) struct CompiledExpression {
    text: String,
    expression: Expression<Function>,
}

#[derive(Debug, Clone)]
pub(crate) enum Function {
    Op(CompiledOp),
    Matches(Regex),
    Backtracking { regex: BacktrackRegex, steps: u64 },
}

/// The ops and patterns that expressions run on texts.
struct Functions<'l>(&'l RegexLimits);

impl Library for Functions<'_> {
    type Function = Function;

    fn compile(&self, function: TextFunction) -> Result<Function, SpecError> {
        let op = match function {
            TextFunction::Trim => DeclaredOp::Trim,
            TextFunction::Lowercase => DeclaredOp::Lowercase,
            TextFunction::Uppercase => DeclaredOp::Uppercase,
            TextFunction::EmptyAsNone => DeclaredOp::EmptyAsNone,
            TextFunction::Split { separator, index } => DeclaredOp::Split { separator, index },
            TextFunction::Extract { pattern } => DeclaredOp::Extract(pattern),
            TextFunction::Replace { pattern, with } => DeclaredOp::Replace { pattern, with },
            TextFunction::Timestamp {
                formats,
                year,
                offset,
                time_zone,
            } => DeclaredOp::Timestamp {
                formats,
                defaults: TimestampDefaults::from_parts(year, offset, time_zone),
            },
            TextFunction::Matches { pattern } => {
                return Ok(match compile(&pattern, "matches.pattern", self.0)? {
                    Pattern::Linear(regex) => Function::Matches(regex),
                    Pattern::Backtracking(regex) => Function::Backtracking {
                        regex,
                        steps: self.0.backtrack_steps,
                    },
                });
            }
        };
        op.compile(self.0).map(Function::Op)
    }
}

impl CompiledExpression {
    /// The expression `text` for the field `name` of the type `ty`.
    pub(crate) fn for_field(
        text: &str,
        name: &str,
        ty: Type,
        limits: &RegexLimits,
    ) -> Result<Self, SpecError> {
        let expression = Expression::for_field(text, ty, &Functions(limits));
        Self::new(text, Some(name), expression)
    }

    pub(crate) fn for_condition(text: &str, limits: &RegexLimits) -> Result<Self, SpecError> {
        let expression = Expression::for_condition(text, &Functions(limits));
        Self::new(text, None, expression)
    }

    fn new(
        text: &str,
        field: Option<&str>,
        expression: Result<Expression<Function>, ExpressionError>,
    ) -> Result<Self, SpecError> {
        match expression {
            Ok(expression) => Ok(Self {
                text: text.to_owned(),
                expression,
            }),
            Err(error) => Err(SpecError::InvalidExpression {
                field: field.map(str::to_owned),
                text: text.to_owned(),
                error: Box::new(error),
            }),
        }
    }

    pub(crate) fn declared_mut(&mut self) -> &mut Expression<Function> {
        &mut self.expression
    }

    pub(crate) fn ops_mut(&mut self) -> impl Iterator<Item = &mut CompiledOp> {
        let functions = self.expression.functions_mut().iter_mut();
        functions.filter_map(|function| match function {
            Function::Op(op) => Some(op),
            _ => None,
        })
    }

    /// In the order of [`ops_mut`](Self::ops_mut).
    pub(crate) fn ops(&self) -> impl Iterator<Item = &CompiledOp> {
        let functions = self.expression.functions().iter();
        functions.filter_map(|function| match function {
            Function::Op(op) => Some(op),
            _ => None,
        })
    }

    #[inline(never)]
    pub(crate) fn value<'a, R: Recorder<'a>>(
        &'a self,
        fields: Fields<'_, 'a>,
        context: &Context,
        recorder: &mut R,
        scratch: &mut MapScratch,
    ) -> Result<Value<'a>, Missing> {
        recorder.expression(&self.text);
        let record = &mut Record {
            fields,
            context,
            recorder,
            scratch,
        };
        let value = self.expression.evaluate(record, fields.memo());
        recorder.evaluated(value.as_ref().ok());
        value
    }

    /// Tests the condition of the rule at `rule` among those of its field.
    #[inline(never)]
    pub(crate) fn holds<'a, R: Recorder<'a>>(
        &'a self,
        rule: usize,
        fields: Fields<'_, 'a>,
        context: &Context,
        recorder: &mut R,
        scratch: &mut MapScratch,
    ) -> bool {
        recorder.condition_expression(rule, &self.text);
        let record = &mut Record {
            fields,
            context,
            recorder,
            scratch,
        };
        let holds = self.expression.holds(record, fields.memo());
        recorder.tested(holds);
        holds
    }
}

struct Record<'e, 'r, 'a, R> {
    fields: Fields<'r, 'a>,
    context: &'e Context,
    recorder: &'e mut R,
    scratch: &'e mut MapScratch,
}

impl<'a, R: Recorder<'a>> Environment<'a, Function> for Record<'_, '_, 'a, R> {
    fn text(&mut self, field: &'a str) -> Option<Cow<'a, str>> {
        let text = self.fields.text(field);
        self.recorder.read(field, text);
        text.cloned()
    }

    fn exists(&mut self, field: &'a str) -> bool {
        let text = self.fields.text(field);
        self.recorder.read(field, text);
        text.is_some() || self.fields.list(field).is_some()
    }

    fn call(&mut self, function: &'a Function, text: Cow<'_, Cow<'a, str>>) -> Option<Value<'a>> {
        match function {
            Function::Op(CompiledOp::Timestamp(reader)) => reader
                .read_rfc3339(&text, self.context.reference())
                .and_then(to_timestamp)
                .map(Value::Timestamp),
            Function::Op(op) => op
                .apply(text.into_owned(), self.context, self.scratch)
                .map(Value::Str),
            Function::Matches(regex) => Some(Value::Bool(regex.is_match(&text))),
            Function::Backtracking { regex, steps } => {
                let mut steps = *steps;
                let found = regex.find_at(&text, 0, &mut Spans::default(), &mut steps);
                found.ok().map(Value::Bool)
            }
        }
    }

    fn convert(&mut self, text: Cow<'a, str>, ty: Type) -> Option<Value<'a>> {
        coerce(text, ty)
    }

    fn timestamp_text(&self, timestamp: Timestamp) -> Option<String> {
        rfc3339_text(timestamp)
    }

    fn called(&mut self, name: &'static str, value: Option<&Value<'a>>) {
        self.recorder.called(name, value);
    }

    fn evaluated(&mut self, value: &Value<'a>) {
        self.recorder.result(value);
    }
}
