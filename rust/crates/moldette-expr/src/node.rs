use moldette_core::{Type, Value};

use crate::parser::Operator;

/// An expression whose types are checked.
#[derive(Debug, Clone)]
pub(crate) enum Node {
    Literal(Value<'static>),
    Field(String),
    Exists(String),
    /// An `int` where the other side is a `float`.
    ToFloat(Box<Node>),
    Not(Box<Node>),
    Negate(Box<Node>),
    /// The conditions of a chain of `&&`, two or more.
    And(Vec<Node>),
    Or(Vec<Node>),
    Coalesce(Box<Node>, Box<Node>),
    Compare(Operator, Box<Node>, Box<Node>),
    CompareNumbers(Operator, Box<Node>, Box<Node>),
    Arithmetic(Operator, Box<Node>, Box<Node>),
    In(Box<Node>, Vec<Value<'static>>),
    If(Box<[Node; 3]>),
    Concat(Vec<Node>),
    SecondsBetween(Box<Node>, Box<Node>),
    Power(Box<Node>, Box<Node>),
    /// Two or more numbers of one type.
    Extreme(Extreme, Vec<Node>),
    Call(Function, Box<Node>),
    /// A part that occurs more than once, with its position in a
    /// [`Memo`](crate::Memo).
    Shared(usize, Box<Node>),
}

impl Node {
    pub(crate) fn operands(&self) -> Vec<&Node> {
        match self {
            Self::Literal(_) | Self::Field(_) | Self::Exists(_) => Vec::new(),
            Self::ToFloat(operand)
            | Self::Not(operand)
            | Self::Negate(operand)
            | Self::In(operand, _)
            | Self::Call(_, operand)
            | Self::Shared(_, operand) => vec![operand],
            Self::Coalesce(left, right)
            | Self::Compare(_, left, right)
            | Self::CompareNumbers(_, left, right)
            | Self::Arithmetic(_, left, right)
            | Self::SecondsBetween(left, right)
            | Self::Power(left, right) => vec![left, right],
            Self::If(parts) => parts.iter().collect(),
            Self::And(parts) | Self::Or(parts) | Self::Concat(parts) | Self::Extreme(_, parts) => {
                parts.iter().collect()
            }
        }
    }

    /// In the order of [`operands`](Self::operands).
    pub(crate) fn operands_mut(&mut self) -> Vec<&mut Node> {
        match self {
            Self::Literal(_) | Self::Field(_) | Self::Exists(_) => Vec::new(),
            Self::ToFloat(operand)
            | Self::Not(operand)
            | Self::Negate(operand)
            | Self::In(operand, _)
            | Self::Call(_, operand)
            | Self::Shared(_, operand) => vec![operand],
            Self::Coalesce(left, right)
            | Self::Compare(_, left, right)
            | Self::CompareNumbers(_, left, right)
            | Self::Arithmetic(_, left, right)
            | Self::SecondsBetween(left, right)
            | Self::Power(left, right) => vec![left, right],
            Self::If(parts) => parts.iter_mut().collect(),
            Self::And(parts) | Self::Or(parts) | Self::Concat(parts) | Self::Extreme(_, parts) => {
                parts.iter_mut().collect()
            }
        }
    }
}

/// Which integer a number becomes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum Rounding {
    /// The closest one, and of two the one further from zero.
    Nearest,
    Down,
    Up,
}

/// Which of several numbers a function gives.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum Extreme {
    Least,
    Greatest,
}

impl Extreme {
    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::Least => "min",
            Self::Greatest => "max",
        }
    }
}

/// A function of one value.
#[derive(Debug, Clone, Copy)]
pub(crate) enum Function {
    /// The conversion to a type other than `string`, named as the type.
    Convert(&'static str, Type),
    String,
    /// A number rounded to a number of decimal places.
    Round(usize),
    ToInteger(Rounding),
    Abs,
    /// A function of the library with its name and position.
    Library(&'static str, usize),
}

impl Function {
    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::Convert(name, _) | Self::Library(name, _) => name,
            Self::String => "string",
            Self::Round(_) | Self::ToInteger(Rounding::Nearest) => "round",
            Self::ToInteger(Rounding::Down) => "floor",
            Self::ToInteger(Rounding::Up) => "ceil",
            Self::Abs => "abs",
        }
    }
}
