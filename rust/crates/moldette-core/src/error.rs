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
