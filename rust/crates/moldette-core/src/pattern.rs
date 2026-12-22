use std::fmt;

use regex_syntax::ast::parse::Parser;
use regex_syntax::ast::{Ast, ErrorKind, RepetitionKind, RepetitionRange};

/// Why a regular expression was rejected (#194).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum PatternErrorKind {
    /// The pattern is not valid in the syntax of the Rust `regex` crate.
    Syntax,
    /// Look-ahead or look-behind, such as `(?=...)`.
    LookAround,
    /// A backreference, such as `\1` or `\k<name>`.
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
    /// without a required text together (#316), in bytes.
    pub size: usize,
    /// The lazy DFA cache of a single pattern, kept by each thread, in bytes.
    pub cache: usize,
    /// The lazy DFA cache of the patterns of a `classify` op without a
    /// required text, kept by each thread, in bytes.
    pub classify_cache: usize,
    /// The steps that the patterns of one parser or op may take on one text
    /// when they need backtracking; with 0 such patterns are rejected (#196).
    pub backtrack_steps: u64,
}

impl Default for RegexLimits {
    fn default() -> Self {
        Self {
            size: 10 << 20,
            cache: 2 << 20,
            classify_cache: 32 << 20,
            backtrack_steps: 0,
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
            ErrorKind::EscapeUnrecognized
                if is_backreference(&pattern[err.span().start.offset..]) =>
            {
                PatternErrorKind::Backreference
            }
            _ => PatternErrorKind::Syntax,
        })?;
    if has_nested_repetition(&ast) {
        return Err(PatternErrorKind::NestedRepetition);
    }
    Ok(())
}

fn is_backreference(escape: &str) -> bool {
    match escape.strip_prefix(r"\k") {
        Some(name) => name.starts_with(['<', '\'', '{']),
        None => escape
            .strip_prefix(r"\g")
            .is_some_and(|group| group.starts_with(|c: char| c.is_ascii_digit())),
    }
}

/// Whether `pattern` has a match of the empty text in some text: an empty
/// pattern, a flag group or an assertion can match it, a literal or a class
/// cannot, a repetition can when its minimum is zero or its expression can,
/// a concatenation when all its parts can and an alternation when one of
/// them can (#209). `false` for a pattern that does not parse.
pub fn can_match_empty(pattern: &str) -> bool {
    Parser::new()
        .parse(pattern)
        .is_ok_and(|ast| matches_empty(&ast))
}

fn matches_empty(ast: &Ast) -> bool {
    match ast {
        Ast::Empty(_) | Ast::Flags(_) | Ast::Assertion(_) => true,
        Ast::Literal(_)
        | Ast::Dot(_)
        | Ast::ClassUnicode(_)
        | Ast::ClassPerl(_)
        | Ast::ClassBracketed(_) => false,
        Ast::Repetition(repetition) => {
            let minimum = match &repetition.op.kind {
                RepetitionKind::ZeroOrOne | RepetitionKind::ZeroOrMore => 0,
                RepetitionKind::OneOrMore => 1,
                RepetitionKind::Range(
                    RepetitionRange::Exactly(min)
                    | RepetitionRange::AtLeast(min)
                    | RepetitionRange::Bounded(min, _),
                ) => *min,
            };
            minimum == 0 || matches_empty(&repetition.ast)
        }
        Ast::Group(group) => matches_empty(&group.ast),
        Ast::Alternation(alternation) => alternation.asts.iter().any(matches_empty),
        Ast::Concat(concat) => concat.asts.iter().all(matches_empty),
    }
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
            (r"(?<w>\w+) \k<w>", Err(PatternErrorKind::Backreference)),
            (r"(?<w>\w+) \k'w'", Err(PatternErrorKind::Backreference)),
            (r"(?<w>\w+) \k{w}", Err(PatternErrorKind::Backreference)),
            (r"(\w+) \g1", Err(PatternErrorKind::Backreference)),
            (r"\kw", Err(PatternErrorKind::Syntax)),
            (r"a\k", Err(PatternErrorKind::Syntax)),
            (r"\gw", Err(PatternErrorKind::Syntax)),
            (r"é\g", Err(PatternErrorKind::Syntax)),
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

    #[test]
    fn finds_patterns_with_an_empty_match() {
        let cases = [
            ("", true),
            ("a*", true),
            ("a?", true),
            ("a{0,3}", true),
            ("a{0}", true),
            (r"\b", true),
            ("^", true),
            ("(?i)", true),
            ("a|", true),
            ("(?:a|b*)", true),
            (r"[^\s\S]*", true),
            ("^a*$", true),
            ("a", false),
            ("a+", false),
            ("a{1,3}", false),
            ("(?:a|b)c*", false),
            (r"\b\w+\b", false),
            (r"[^\s\S]", false),
            ("(", false),
        ];
        for (pattern, expected) in cases {
            assert_eq!(can_match_empty(pattern), expected, "{pattern}");
        }
    }
}
