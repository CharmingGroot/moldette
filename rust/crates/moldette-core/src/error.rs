use std::fmt;

use crate::PatternErrorKind;

/// An error found while building a spec. Data errors are never reported here.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum SpecError {
    EmptyFieldName,
    InvalidFieldName(String),
    DuplicateField(String),
    UnknownField(String),
    DuplicateRule(String),
    InvalidPath(String),
    InvalidArgument {
        name: String,
        value: String,
    },
    /// A regular expression was rejected; `name` is the argument it was
    /// given as (#194).
    InvalidPattern {
        name: String,
        pattern: String,
        kind: PatternErrorKind,
    },
    /// An expression was rejected. `field` is the output field of its rule,
    /// or `None` for the expression of a condition (#341).
    InvalidExpression {
        field: Option<String>,
        text: String,
        error: Box<ExpressionError>,
    },
}

/// Why an expression was rejected and where (#341).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExpressionError {
    kind: ExpressionErrorKind,
    message: String,
    offset: usize,
}

impl ExpressionError {
    /// An error at the byte `offset` of the expression.
    pub fn new(kind: ExpressionErrorKind, message: impl Into<String>, offset: usize) -> Self {
        Self {
            kind,
            message: message.into(),
            offset,
        }
    }

    pub fn kind(&self) -> ExpressionErrorKind {
        self.kind
    }

    pub fn message(&self) -> &str {
        &self.message
    }

    pub fn offset(&self) -> usize {
        self.offset
    }
}

/// The kind of an [`ExpressionError`], the same in every implementation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum ExpressionErrorKind {
    Syntax,
    /// An operator, a function, the field or the condition does not take the
    /// type.
    Type,
    /// A function that does not exist or an argument it does not take.
    Argument,
    /// Too long, too deep or too many nodes.
    Limit,
    Pattern(PatternErrorKind),
}

impl fmt::Display for SpecError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::EmptyFieldName => f.write_str("field name is empty"),
            Self::InvalidFieldName(name) => {
                write!(f, "field name `{name}` contains `[` or `]`")
            }
            Self::DuplicateField(name) => write!(f, "field `{name}` is declared more than once"),
            Self::UnknownField(name) => write!(f, "field `{name}` is not in the output schema"),
            Self::DuplicateRule(name) => {
                write!(f, "field `{name}` has a rule after a rule without `when`")
            }
            Self::InvalidPath(path) => write!(f, "path `{path}` is not valid"),
            Self::InvalidArgument { name, value } => {
                write!(f, "argument `{name}` has invalid value `{value}`")
            }
            Self::InvalidPattern {
                name,
                pattern,
                kind,
            } => write!(f, "argument `{name}` has pattern `{pattern}`: {kind}"),
            Self::InvalidExpression { text, error, .. } => {
                let before = text.get(..error.offset).unwrap_or(text);
                let character = before.chars().count() + 1;
                write!(
                    f,
                    "expression is not valid at character {character}: {}",
                    error.message
                )
            }
        }
    }
}

impl std::error::Error for SpecError {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn invalid_argument_names_the_argument_and_value() {
        let err = SpecError::InvalidArgument {
            name: "delimiter".into(),
            value: "\"".into(),
        };
        assert_eq!(
            err.to_string(),
            "argument `delimiter` has invalid value `\"`"
        );
    }

    #[test]
    fn invalid_expression_counts_characters() {
        let err = SpecError::InvalidExpression {
            field: None,
            text: "\"ß\" +".into(),
            error: Box::new(ExpressionError::new(
                ExpressionErrorKind::Syntax,
                "expected a value",
                6,
            )),
        };
        assert_eq!(
            err.to_string(),
            "expression is not valid at character 6: expected a value"
        );
    }

    #[test]
    fn invalid_pattern_names_the_argument_pattern_and_kind() {
        let err = SpecError::InvalidPattern {
            name: "extract.pattern".into(),
            pattern: "a++".into(),
            kind: PatternErrorKind::NestedRepetition,
        };
        assert_eq!(
            err.to_string(),
            "argument `extract.pattern` has pattern `a++`: a repetition of a repetition needs a group"
        );
    }
}
