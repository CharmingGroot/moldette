use std::borrow::Cow;
use std::cmp::Ordering;

use moldette_core::{ExpressionError, ExpressionErrorKind, Timestamp, Type, Value};

use crate::checker::Checker;
use crate::library::{Library, TextFunction};
use crate::memo::{Memo, Missing};
use crate::node::{Extreme, Function, Node};
use crate::number::{float_text, power, round, seconds_between, to_int, to_integer};
use crate::parser::{Operator, parse};

/// What an expression reads for one record, and the functions the caller runs.
pub trait Environment<'a, F> {
    /// The text of a field, or `None` when it is not in the record.
    fn text(&mut self, field: &'a str) -> Option<Cow<'a, str>>;

    /// Whether a field is in the record, as a text or as a list.
    fn exists(&mut self, field: &'a str) -> bool;

    /// Runs a function of the [`Library`].
    fn call(&mut self, function: &'a F, text: Cow<'_, Cow<'a, str>>) -> Option<Value<'a>>;

    /// Converts a text as a field of the type `ty` does.
    fn convert(&mut self, text: Cow<'a, str>, ty: Type) -> Option<Value<'a>>;

    /// The text of a timestamp in a response.
    fn timestamp_text(&self, timestamp: Timestamp) -> Option<String>;

    /// Tells the value of a function that ran, or `None` when it failed.
    fn called(&mut self, _name: &'static str, _value: Option<&Value<'a>>) {}

    /// Tells the value of the whole expression, before it is converted to the
    /// type of the field.
    fn evaluated(&mut self, _value: &Value<'a>) {}
}

/// An expression that passed all checks.
#[derive(Debug, Clone)]
pub struct Expression<F> {
    pub(crate) root: Node,
    functions: Vec<F>,
    pub(crate) declared: Vec<TextFunction>,
    conversion: Option<Type>,
}

impl<F> Expression<F> {
    /// An expression for a field of the type `ty`. Its value is of this type,
    /// converted from a text, or from an `int` for a `float`.
    pub fn for_field(
        text: &str,
        ty: Type,
        library: &impl Library<Function = F>,
    ) -> Result<Self, ExpressionError> {
        Self::build(text, ty, library, |given| {
            given == Type::String || (given, ty) == (Type::Int, Type::Float)
        })
    }

    /// An expression that gives a `bool` for [`holds`](Self::holds).
    pub fn for_condition(
        text: &str,
        library: &impl Library<Function = F>,
    ) -> Result<Self, ExpressionError> {
        Self::build(text, Type::Bool, library, |_| false)
    }

    fn build(
        text: &str,
        ty: Type,
        library: &impl Library<Function = F>,
        converts: impl Fn(Type) -> bool,
    ) -> Result<Self, ExpressionError> {
        let mut checker = Checker::new(library);
        let (root, given) = checker.check(parse(text)?)?;
        if given != ty && !converts(given) {
            let message = format!("the expression gives {given}, not {ty}");
            return Err(ExpressionError::new(ExpressionErrorKind::Type, message, 0));
        }
        let (functions, declared) = checker.into_functions();
        Ok(Self {
            root,
            functions,
            declared,
            conversion: (given != ty).then_some(ty),
        })
    }

    /// The functions of the [`Library`], in the order of the text.
    pub fn functions(&self) -> &[F] {
        &self.functions
    }

    pub fn functions_mut(&mut self) -> &mut [F] {
        &mut self.functions
    }

    /// The value for one record. With a `memo`, a part that
    /// [`share_parts`](crate::share_parts) found is computed once for all
    /// expressions, and `environment` is told about it only then.
    pub fn evaluate<'a>(
        &'a self,
        environment: &mut impl Environment<'a, F>,
        memo: Option<&Memo<'a>>,
    ) -> Result<Value<'a>, Missing> {
        let mut evaluation = Evaluation {
            functions: &self.functions,
            environment,
            memo,
        };
        let value = evaluation.value(&self.root)?.into_owned();
        evaluation.environment.evaluated(&value);
        match (self.conversion, value) {
            (Some(ty), Value::Str(text)) => {
                (evaluation.environment.convert(text, ty)).ok_or(Missing::Failed("type"))
            }
            (Some(_), value) => Ok(as_float(value)),
            (None, value) => Ok(value),
        }
    }

    /// Whether the expression gives `true`.
    pub fn holds<'a>(
        &'a self,
        environment: &mut impl Environment<'a, F>,
        memo: Option<&Memo<'a>>,
    ) -> bool {
        self.evaluate(environment, memo) == Ok(Value::Bool(true))
    }
}

struct Evaluation<'a, 'e, F, E> {
    functions: &'a [F],
    environment: &'e mut E,
    memo: Option<&'e Memo<'a>>,
}

/// A value of the evaluation, borrowed from the [`Memo`] when it is there.
type Computed<'e, 'a> = Result<Cow<'e, Value<'a>>, Missing>;

impl<'a, 'e, F, E: Environment<'a, F>> Evaluation<'a, 'e, F, E> {
    fn value(&mut self, node: &'a Node) -> Computed<'e, 'a> {
        Ok(Cow::Owned(match node {
            Node::Literal(value) => borrowed(value),
            Node::Field(name) => Value::Str(self.environment.text(name).ok_or(Missing::Absent)?),
            Node::ToFloat(_)
            | Node::Negate(_)
            | Node::Arithmetic(..)
            | Node::Power(..)
            | Node::Extreme(..) => self.number(node)?.into(),
            Node::Coalesce(first, second) => {
                return self
                    .value(first)
                    .or_else(|missing| match self.value(second) {
                        Err(Missing::Absent) => Err(missing),
                        other => other,
                    });
            }
            Node::If(parts) => {
                let [condition, yes, no] = &**parts;
                let is_yes = self.test(condition)?;
                let value = self.value(if is_yes { yes } else { no })?;
                self.environment.called("if", Some(&value));
                return Ok(value);
            }
            Node::Concat(parts) => {
                let mut joined = String::new();
                for part in parts {
                    if let Value::Str(text) = &*self.value(part)? {
                        joined.push_str(text);
                    }
                }
                let value = Value::Str(Cow::Owned(joined));
                self.environment.called("concat", Some(&value));
                value
            }
            Node::SecondsBetween(from, to) => {
                let (from, to) = (self.value(from)?, self.value(to)?);
                let (Value::Timestamp(from), Value::Timestamp(to)) = (&*from, &*to) else {
                    return Err(Missing::Absent);
                };
                let value = Value::Float(seconds_between(*from, *to));
                self.environment.called("seconds_between", Some(&value));
                value
            }
            Node::Call(function, argument) => {
                let argument = self.value(argument)?;
                let value = self.call(*function, argument);
                self.environment.called(function.name(), value.as_ref());
                value.ok_or(Missing::Failed(match function {
                    Function::Convert(..) => "type",
                    _ => function.name(),
                }))?
            }
            Node::Shared(position, part) => {
                let Some(result) = self.memo.and_then(|memo| memo.part(*position)) else {
                    return self.value(part);
                };
                let result = match result.get() {
                    Some(result) => result,
                    None => {
                        let value = self.value(part).map(Cow::into_owned);
                        result.get_or_init(|| value)
                    }
                };
                return result
                    .as_ref()
                    .map(Cow::Borrowed)
                    .map_err(|missing| *missing);
            }
            Node::Exists(_)
            | Node::Not(_)
            | Node::And(_)
            | Node::Or(_)
            | Node::Compare(..)
            | Node::CompareNumbers(..)
            | Node::In(..) => Value::Bool(self.test(node)?),
        }))
    }

    /// The value of a node that gives a `bool`.
    fn test(&mut self, node: &'a Node) -> Result<bool, Missing> {
        Ok(match node {
            Node::Literal(value) => *value == Value::Bool(true),
            Node::Exists(name) => {
                let exists = self.environment.exists(name);
                self.environment
                    .called("exists", Some(&Value::Bool(exists)));
                exists
            }
            Node::Not(value) => !self.test(value)?,
            Node::And(parts) => self.decided_by(false, parts)?,
            Node::Or(parts) => self.decided_by(true, parts)?,
            Node::Coalesce(first, second) => match self.test(first) {
                Ok(value) => value,
                Err(missing) => match self.test(second) {
                    Err(Missing::Absent) => return Err(missing),
                    other => other?,
                },
            },
            Node::Compare(operator, left, right) => {
                let (left, right) = (self.value(left)?, self.value(right)?);
                order(&left, &right).is_some_and(|ordering| holds(*operator, ordering))
            }
            Node::CompareNumbers(operator, left, right) => {
                let (left, right) = (self.number(left)?, self.number(right)?);
                (left.order(right)).is_some_and(|ordering| holds(*operator, ordering))
            }
            Node::In(value, items) => {
                let value = self.value(value)?;
                let is_equal = |item| order(&value, item).is_some_and(Ordering::is_eq);
                items.iter().any(is_equal)
            }
            Node::Shared(position, part) => match self.memo.and_then(|memo| memo.part(*position)) {
                None => self.test(part)?,
                Some(result) => match result.get() {
                    Some(result) => {
                        (result.as_ref()).map_err(|missing| *missing)? == &Value::Bool(true)
                    }
                    None => {
                        let value = self.test(part);
                        result.get_or_init(|| value.map(Value::Bool));
                        value?
                    }
                },
            },
            _ => *self.value(node)? == Value::Bool(true),
        })
    }

    /// The value of a node that gives an `int` or a `float`.
    fn number(&mut self, node: &'a Node) -> Result<Number, Missing> {
        Ok(match node {
            Node::ToFloat(value) => Number::Float(self.number(value)?.to_f64()),
            Node::Negate(value) => self.number(value)?.negated().ok_or(Missing::Failed("-"))?,
            Node::Arithmetic(operator, left, right) => {
                let (left, right) = (self.number(left)?, self.number(right)?);
                arithmetic(*operator, left, right).ok_or(Missing::Failed(operator.symbol()))?
            }
            Node::If(parts) => {
                let [condition, yes, no] = &**parts;
                let is_yes = self.test(condition)?;
                let number = self.number(if is_yes { yes } else { no })?;
                self.environment.called("if", Some(&number.into()));
                number
            }
            Node::Power(base, exponent) => {
                let (base, exponent) = (self.number(base)?, self.number(exponent)?);
                let value = power(base.to_f64(), exponent.to_f64()).map(Value::Float);
                self.environment.called("pow", value.as_ref());
                Number::of(&value.ok_or(Missing::Failed("pow"))?)?
            }
            Node::Extreme(extreme, parts) => {
                let mut chosen: Option<Number> = None;
                for part in parts {
                    let number = self.number(part)?;
                    let is_closer = |current: Number| match number.order(current) {
                        Some(Ordering::Less) => *extreme == Extreme::Least,
                        Some(Ordering::Greater) => *extreme == Extreme::Greatest,
                        _ => false,
                    };
                    if chosen.is_none_or(is_closer) {
                        chosen = Some(number);
                    }
                }
                let number = chosen.ok_or(Missing::Absent)?;
                self.environment
                    .called(extreme.name(), Some(&number.into()));
                number
            }
            Node::Literal(value) => Number::of(value)?,
            _ => Number::of(&*self.value(node)?)?,
        })
    }

    /// `&&` when `decisive` is `false` and `||` when it is `true`: one
    /// condition with this value decides the result, also when another has
    /// none.
    fn decided_by(&mut self, decisive: bool, parts: &'a [Node]) -> Result<bool, Missing> {
        let mut result = Ok(!decisive);
        for part in parts {
            let value = self.test(part);
            if value == Ok(decisive) {
                return value;
            }
            result = result.and(value);
        }
        result
    }

    fn call(&mut self, function: Function, value: Cow<'_, Value<'a>>) -> Option<Value<'a>> {
        if let Function::Library(_, index) = function {
            let text = match value {
                Cow::Borrowed(Value::Str(text)) => Cow::Borrowed(text),
                Cow::Owned(Value::Str(text)) => Cow::Owned(text),
                _ => return None,
            };
            return self.environment.call(self.functions.get(index)?, text);
        }
        match (function, value.into_owned()) {
            (Function::Convert(_, ty), Value::Str(text)) => self.environment.convert(text, ty),
            (Function::Convert(_, Type::Int), Value::Float(value)) => to_int(value).map(Value::Int),
            (Function::Convert(_, Type::Float), value) => Some(as_float(value)),
            (Function::Convert(..), value) => Some(value),
            (Function::String, value) => {
                let time = |timestamp| self.environment.timestamp_text(timestamp);
                value_text(value, time).map(Value::Str)
            }
            (Function::Round(digits), value) => match as_float(value) {
                Value::Float(value) => {
                    let value = round(value, digits);
                    value.is_finite().then_some(Value::Float(value))
                }
                _ => None,
            },
            (Function::ToInteger(rounding), Value::Float(value)) => {
                to_integer(value, rounding).map(Value::Int)
            }
            (Function::ToInteger(_), value) => Some(value),
            (Function::Abs, Value::Int(value)) => value.checked_abs().map(Value::Int),
            (Function::Abs, Value::Float(value)) => Some(Value::Float(value.abs())),
            (Function::Abs, _) => None,
            (Function::Library(..), _) => None,
        }
    }
}

/// The text that `string` gives for a value, with that of a timestamp from
/// `timestamp_text`.
#[deny(
    clippy::wildcard_enum_match_arm,
    reason = "a new variant needs an arm of its own (#353)"
)]
pub fn value_text<'a>(
    value: Value<'a>,
    timestamp_text: impl Fn(Timestamp) -> Option<String>,
) -> Option<Cow<'a, str>> {
    Some(Cow::Owned(match value {
        Value::Str(text) => return Some(text),
        Value::Int(value) => value.to_string(),
        Value::Float(value) => float_text(value),
        Value::Bool(value) => value.to_string(),
        Value::Timestamp(value) => timestamp_text(value)?,
        Value::Ip(value) => value.to_string(),
        Value::List(_) => return None,
        _ => return None,
    }))
}

fn borrowed<'a>(value: &'a Value<'static>) -> Value<'a> {
    match value {
        Value::Str(text) => Value::Str(Cow::Borrowed(text)),
        other => other.clone(),
    }
}

fn as_float(value: Value<'_>) -> Value<'_> {
    match value {
        Value::Int(value) => Value::Float(value as f64),
        other => other,
    }
}

#[derive(Debug, Clone, Copy)]
enum Number {
    Int(i64),
    Float(f64),
}

impl Number {
    fn of(value: &Value<'_>) -> Result<Self, Missing> {
        match value {
            Value::Int(value) => Ok(Self::Int(*value)),
            Value::Float(value) => Ok(Self::Float(*value)),
            _ => Err(Missing::Absent),
        }
    }

    fn to_f64(self) -> f64 {
        match self {
            Self::Int(value) => value as f64,
            Self::Float(value) => value,
        }
    }

    fn negated(self) -> Option<Self> {
        match self {
            Self::Int(value) => value.checked_neg().map(Self::Int),
            Self::Float(value) => Some(Self::Float(-value)),
        }
    }

    fn order(self, other: Self) -> Option<Ordering> {
        match (self, other) {
            (Self::Int(left), Self::Int(right)) => Some(left.cmp(&right)),
            _ => self.to_f64().partial_cmp(&other.to_f64()),
        }
    }
}

impl From<Number> for Value<'_> {
    fn from(number: Number) -> Self {
        match number {
            Number::Int(value) => Self::Int(value),
            Number::Float(value) => Self::Float(value),
        }
    }
}

fn arithmetic(operator: Operator, left: Number, right: Number) -> Option<Number> {
    match (left, right) {
        (Number::Int(left), Number::Int(right)) => match operator {
            Operator::Add => left.checked_add(right),
            Operator::Subtract => left.checked_sub(right),
            Operator::Multiply => left.checked_mul(right),
            Operator::Remainder if right != 0 => Some(left.wrapping_rem(right)),
            _ => None,
        }
        .map(Number::Int),
        _ => {
            let (left, right) = (left.to_f64(), right.to_f64());
            let result = match operator {
                Operator::Add => left + right,
                Operator::Subtract => left - right,
                Operator::Multiply => left * right,
                Operator::Divide => left / right,
                _ => return None,
            };
            result.is_finite().then_some(Number::Float(result))
        }
    }
}

fn order(left: &Value<'_>, right: &Value<'_>) -> Option<Ordering> {
    match (left, right) {
        (Value::Str(left), Value::Str(right)) => Some(left.cmp(right)),
        (Value::Int(_) | Value::Float(_), Value::Int(_) | Value::Float(_)) => {
            Number::of(left).ok()?.order(Number::of(right).ok()?)
        }
        (Value::Bool(left), Value::Bool(right)) => Some(left.cmp(right)),
        (Value::Timestamp(left), Value::Timestamp(right)) => {
            Some((left.seconds(), left.nanos()).cmp(&(right.seconds(), right.nanos())))
        }
        (Value::Ip(left), Value::Ip(right)) => Some(left.cmp(right)),
        _ => None,
    }
}

fn holds(operator: Operator, ordering: Ordering) -> bool {
    match operator {
        Operator::Equal => ordering.is_eq(),
        Operator::NotEqual => ordering.is_ne(),
        Operator::Less => ordering.is_lt(),
        Operator::LessOrEqual => ordering.is_le(),
        Operator::Greater => ordering.is_gt(),
        Operator::GreaterOrEqual => ordering.is_ge(),
        _ => false,
    }
}
