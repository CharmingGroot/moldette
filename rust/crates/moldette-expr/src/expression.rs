use std::borrow::Cow;
use std::cmp::Ordering;

use moldette_core::{ExpressionError, ExpressionErrorKind, Timestamp, Type, Value};

use crate::checker::Checker;
use crate::library::Library;
use crate::node::{Function, Node};
use crate::number::{float_text, round, to_int};
use crate::parser::{Operator, parse};

/// What an expression reads for one record, and the functions the caller runs.
pub trait Environment<'a, F> {
    /// The text of a field, or `None` when it is not in the record.
    fn text(&mut self, field: &'a str) -> Option<Cow<'a, str>>;

    /// Whether a field is in the record, as a text or as a list.
    fn exists(&mut self, field: &'a str) -> bool;

    /// Runs a function of the [`Library`].
    fn call(&mut self, function: &'a F, text: Cow<'a, str>) -> Option<Value<'a>>;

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

/// Why an expression gives no value.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Missing {
    /// A field it needs is not in the record.
    Absent,
    /// The function or operator of this name failed, or `type` for a
    /// conversion.
    Failed(&'static str),
}

/// An expression that passed all checks.
#[derive(Debug, Clone)]
pub struct Expression<F> {
    root: Node,
    functions: Vec<F>,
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
        Ok(Self {
            root,
            functions: checker.into_functions(),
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

    pub fn evaluate<'a>(
        &'a self,
        environment: &mut impl Environment<'a, F>,
    ) -> Result<Value<'a>, Missing> {
        let mut evaluation = Evaluation {
            functions: &self.functions,
            environment,
        };
        let value = evaluation.value(&self.root)?;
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
    pub fn holds<'a>(&'a self, environment: &mut impl Environment<'a, F>) -> bool {
        self.evaluate(environment) == Ok(Value::Bool(true))
    }
}

struct Evaluation<'a, 'e, F, E> {
    functions: &'a [F],
    environment: &'e mut E,
}

impl<'a, F, E: Environment<'a, F>> Evaluation<'a, '_, F, E> {
    fn value(&mut self, node: &'a Node) -> Result<Value<'a>, Missing> {
        Ok(match node {
            Node::Literal(value) => borrowed(value),
            Node::Field(name) => Value::Str(self.environment.text(name).ok_or(Missing::Absent)?),
            Node::Exists(name) => {
                let value = Value::Bool(self.environment.exists(name));
                self.environment.called("exists", Some(&value));
                value
            }
            Node::ToFloat(value) => as_float(self.value(value)?),
            Node::Not(value) => Value::Bool(self.value(value)? == Value::Bool(false)),
            Node::Negate(value) => match self.value(value)? {
                Value::Int(value) => Value::Int(value.checked_neg().ok_or(Missing::Failed("-"))?),
                Value::Float(value) => Value::Float(-value),
                other => other,
            },
            Node::And(left, right) => self.decided_by(false, left, right)?,
            Node::Or(left, right) => self.decided_by(true, left, right)?,
            Node::Coalesce(first, second) => match self.value(first) {
                Ok(value) => value,
                Err(missing) => match self.value(second) {
                    Err(Missing::Absent) => return Err(missing),
                    other => return other,
                },
            },
            Node::Compare(operator, left, right) => {
                let (left, right) = (self.value(left)?, self.value(right)?);
                let ordering = order(&left, &right);
                Value::Bool(ordering.is_some_and(|ordering| holds(*operator, ordering)))
            }
            Node::Arithmetic(operator, left, right) => {
                let (left, right) = (self.value(left)?, self.value(right)?);
                arithmetic(*operator, left, right).ok_or(Missing::Failed(operator.symbol()))?
            }
            Node::In(value, items) => {
                let value = self.value(value)?;
                let is_equal = |item| order(&value, item).is_some_and(Ordering::is_eq);
                Value::Bool(items.iter().any(is_equal))
            }
            Node::If(parts) => {
                let [condition, yes, no] = &**parts;
                let is_yes = self.value(condition)? == Value::Bool(true);
                let value = self.value(if is_yes { yes } else { no })?;
                self.environment.called("if", Some(&value));
                value
            }
            Node::Concat(parts) => {
                let mut joined = String::new();
                for part in parts {
                    if let Value::Str(text) = self.value(part)? {
                        joined.push_str(&text);
                    }
                }
                let value = Value::Str(Cow::Owned(joined));
                self.environment.called("concat", Some(&value));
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
        })
    }

    /// `&&` when `decisive` is `false` and `||` when it is `true`: one side
    /// with this value decides the result, also when the other has none.
    fn decided_by(
        &mut self,
        decisive: bool,
        left: &'a Node,
        right: &'a Node,
    ) -> Result<Value<'a>, Missing> {
        let decisive = Value::Bool(decisive);
        let left = self.value(left);
        if left.as_ref() == Ok(&decisive) {
            return left;
        }
        let right = self.value(right);
        if left.is_ok() || right.as_ref() == Ok(&decisive) {
            right
        } else {
            left
        }
    }

    fn call(&mut self, function: Function, value: Value<'a>) -> Option<Value<'a>> {
        match (function, value) {
            (Function::Convert(_, ty), Value::Str(text)) => self.environment.convert(text, ty),
            (Function::Convert(_, Type::Int), Value::Float(value)) => to_int(value).map(Value::Int),
            (Function::Convert(_, Type::Float), value) => Some(as_float(value)),
            (Function::Convert(..), value) => Some(value),
            (Function::String, value) => {
                let time = |timestamp| self.environment.timestamp_text(timestamp);
                value_text(value, time).map(Value::Str)
            }
            (Function::Round(digits), value) => match as_float(value) {
                Value::Float(value) => finite(round(value, digits)),
                _ => None,
            },
            (Function::Library(_, index), Value::Str(text)) => {
                self.environment.call(self.functions.get(index)?, text)
            }
            (Function::Library(..), _) => None,
        }
    }
}

/// The text that `string` gives for a value, with that of a timestamp from
/// `timestamp_text`.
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

fn finite(value: f64) -> Option<Value<'static>> {
    value.is_finite().then_some(Value::Float(value))
}

fn arithmetic<'a>(operator: Operator, left: Value<'a>, right: Value<'a>) -> Option<Value<'a>> {
    match (left, right) {
        (Value::Int(left), Value::Int(right)) => match operator {
            Operator::Add => left.checked_add(right),
            Operator::Subtract => left.checked_sub(right),
            Operator::Multiply => left.checked_mul(right),
            Operator::Remainder if right != 0 => Some(left.wrapping_rem(right)),
            _ => None,
        }
        .map(Value::Int),
        (Value::Float(left), Value::Float(right)) => match operator {
            Operator::Add => finite(left + right),
            Operator::Subtract => finite(left - right),
            Operator::Multiply => finite(left * right),
            Operator::Divide => finite(left / right),
            _ => None,
        },
        _ => None,
    }
}

fn order(left: &Value<'_>, right: &Value<'_>) -> Option<Ordering> {
    match (left, right) {
        (Value::Str(left), Value::Str(right)) => Some(left.cmp(right)),
        (Value::Int(left), Value::Int(right)) => Some(left.cmp(right)),
        (Value::Int(left), Value::Float(right)) => (*left as f64).partial_cmp(right),
        (Value::Float(left), Value::Int(right)) => left.partial_cmp(&(*right as f64)),
        (Value::Float(left), Value::Float(right)) => left.partial_cmp(right),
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
