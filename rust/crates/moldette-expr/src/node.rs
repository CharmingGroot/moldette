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
    And(Box<Node>, Box<Node>),
    Or(Box<Node>, Box<Node>),
    Coalesce(Box<Node>, Box<Node>),
    Compare(Operator, Box<Node>, Box<Node>),
    Arithmetic(Operator, Box<Node>, Box<Node>),
    In(Box<Node>, Vec<Value<'static>>),
    If(Box<[Node; 3]>),
    Concat(Vec<Node>),
    Call(Function, Box<Node>),
}

/// A function of one value.
#[derive(Debug, Clone, Copy)]
pub(crate) enum Function {
    /// The conversion to a type other than `string`, named as the type.
    Convert(&'static str, Type),
    String,
    Round(usize),
    /// A function of the library with its name and position.
    Library(&'static str, usize),
}

impl Function {
    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::Convert(name, _) | Self::Library(name, _) => name,
            Self::String => "string",
            Self::Round(_) => "round",
        }
    }
}
