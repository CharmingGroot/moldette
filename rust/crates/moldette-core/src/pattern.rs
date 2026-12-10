use std::fmt;

use regex_syntax::ast::parse::Parser;
use regex_syntax::ast::{Ast, ErrorKind};

/// Why a regular expression was rejected (#194).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum PatternErrorKind {
    /// The pattern is not valid in the syntax of the Rust `regex` crate.
    Syntax,
    /// Look-ahead or look-behind, such as `(?=...)`.
    LookAround,
    /// A backreference, such as `\1`.
    Backreference,
    /// An atomic group, `(?>...)`.
    AtomicGroup,
    /// A repetition applied to a repetition without a group, such as the
    /// possessive `a++` or `a**`.
    NestedRepetition,
    /// The pattern exceeds a limit of the implementation, such as its compiled
    /// size.
    Limit,
}

impl fmt::Display for PatternErrorKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Syntax => "syntax error",
            Self::LookAround => "look-around is not supported",
            Self::Backreference => "backreferences are not supported",
            Self::AtomicGroup => "atomic groups are not supported",
            Self::NestedRepetition => "a repetition of a repetition needs a group",
            Self::Limit => "exceeds a limit",
        })
    }
}

/// The limits the layers compile their regular expressions with (#193).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub struct RegexLimits {
    /// The compiled size of a pattern, or of the patterns of a `classify` op
    /// together, in bytes.
    pub size: usize,
    /// The lazy DFA cache of a single pattern, kept by each thread, in bytes.
    pub cache: usize,
    /// The lazy DFA cache of the patterns of a `classify` op, kept by each
    /// thread, in bytes.
    pub classify_cache: usize,
}

impl Default for RegexLimits {
    fn default() -> Self {
        Self {
            size: 10 << 20,
            cache: 2 << 20,
            classify_cache: 32 << 20,
        }
    }
}

/// Checks `pattern` for the constructs moldette rejects before it is
/// compiled: syntax errors, look-around, backreferences, atomic groups and
/// repetitions of repetitions (#194).
pub fn check_pattern(pattern: &str) -> Result<(), PatternErrorKind> {
    let ast = Parser::new()
        .parse(pattern)
        .map_err(|err| match err.kind() {
            ErrorKind::UnsupportedLookAround => PatternErrorKind::LookAround,
            ErrorKind::UnsupportedBackreference => PatternErrorKind::Backreference,
            ErrorKind::FlagUnrecognized if pattern[err.span().start.offset..].starts_with('>') => {
                PatternErrorKind::AtomicGroup
            }
            _ => PatternErrorKind::Syntax,
        })?;
    if has_nested_repetition(&ast) {
        return Err(PatternErrorKind::NestedRepetition);
    }
    Ok(())
}

fn has_nested_repetition(ast: &Ast) -> bool {
    match ast {
        Ast::Repetition(repetition) => {
            matches!(*repetition.ast, Ast::Repetition(_)) || has_nested_repetition(&repetition.ast)
        }
        Ast::Group(group) => has_nested_repetition(&group.ast),
        Ast::Alternation(alternation) => alternation.asts.iter().any(has_nested_repetition),
        Ast::Concat(concat) => concat.asts.iter().any(has_nested_repetition),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classifies_rejected_patterns() {
        let cases = [
            ("a+b", Ok(())),
            ("(a+)+", Ok(())),
            ("a+?", Ok(())),
            ("a{2,3}?", Ok(())),
            ("[a+]+", Ok(())),
            (r"\++", Ok(())),
            ("a(", Err(PatternErrorKind::Syntax)),
            ("foo(?=bar)", Err(PatternErrorKind::LookAround)),
            (r"(?<!\d)\d", Err(PatternErrorKind::LookAround)),
            (r"(\w+) \1", Err(PatternErrorKind::Backreference)),
            ("(?>a+)b", Err(PatternErrorKind::AtomicGroup)),
            ("(?x)a", Ok(())),
            ("(?q)a", Err(PatternErrorKind::Syntax)),
            ("a++a", Err(PatternErrorKind::NestedRepetition)),
            ("a*+", Err(PatternErrorKind::NestedRepetition)),
            ("a?+", Err(PatternErrorKind::NestedRepetition)),
            ("a{2}+", Err(PatternErrorKind::NestedRepetition)),
            ("a**", Err(PatternErrorKind::NestedRepetition)),
            ("x|(b(c++))", Err(PatternErrorKind::NestedRepetition)),
        ];
        for (pattern, expected) in cases {
            assert_eq!(check_pattern(pattern), expected, "{pattern}");
        }
    }
}
