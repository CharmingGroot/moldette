mod memo;
mod parse;
mod program;
mod run;

use std::fmt;
use std::sync::Arc;

use crate::{PatternErrorKind, RegexLimits, check_pattern};
use program::Program;

/// A pattern with look-around, backreferences, atomic groups or possessive
/// repetitions, which is matched by trying one way after another (#196).
///
/// Every instruction and every character that a search looks at is one step,
/// and a search that runs out of steps stops. Its time is therefore bounded
/// whatever the pattern and the text are. A long search also remembers the
/// places where the rest of the pattern failed, so that it does not try them
/// again.
#[derive(Clone)]
pub struct BacktrackRegex {
    program: Arc<Program>,
    names: Arc<[Option<String>]>,
    matches_empty: bool,
}

/// A search that ran out of steps.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StepLimitError;

impl fmt::Display for StepLimitError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("the pattern reached the limit of `backtrack_steps`")
    }
}

impl std::error::Error for StepLimitError {}

/// The positions of the groups of a match; group 0 is the whole match.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Spans(Vec<Option<usize>>);

impl Spans {
    pub fn get(&self, group: usize) -> Option<(usize, usize)> {
        let start = self.0.get(group * 2).copied().flatten()?;
        let end = self.0.get(group * 2 + 1).copied().flatten()?;
        Some((start, end))
    }
}

impl BacktrackRegex {
    /// Compiles `pattern` into at most `size` bytes.
    pub fn new(pattern: &str, size: usize) -> Result<Self, PatternErrorKind> {
        let parsed = parse::parse(pattern)?;
        Ok(Self {
            program: Arc::new(program::compile(&parsed, size)?),
            matches_empty: program::matches_empty(&parsed.node, &parsed.node),
            names: parsed.names.into(),
        })
    }

    /// The name of each group, group 0 included.
    pub fn group_names(&self) -> impl ExactSizeIterator<Item = Option<&str>> {
        self.names.iter().map(Option::as_deref)
    }

    /// Whether the pattern has a match of the empty text in some text, as
    /// [`can_match_empty`](crate::can_match_empty) decides it.
    pub fn can_match_empty(&self) -> bool {
        self.matches_empty
    }

    /// Finds the first match that starts at or after `start` and writes its
    /// groups to `spans`. The search takes its steps from `steps`.
    pub fn find_at(
        &self,
        text: &str,
        start: usize,
        spans: &mut Spans,
        steps: &mut u64,
    ) -> Result<bool, StepLimitError> {
        run::search(
            &self.program,
            self.names.len(),
            text,
            start,
            steps,
            &mut spans.0,
        )
    }
}

impl RegexLimits {
    /// Checks `pattern` and compiles it for backtracking when it has
    /// look-around, a backreference, an atomic group or a possessive
    /// repetition. `None` is a pattern for the linear-time engine.
    #[doc(hidden)]
    pub fn backtracking(&self, pattern: &str) -> Result<Option<BacktrackRegex>, PatternErrorKind> {
        match check_pattern(pattern) {
            Ok(()) => Ok(None),
            Err(
                PatternErrorKind::LookAround
                | PatternErrorKind::Backreference
                | PatternErrorKind::AtomicGroup
                | PatternErrorKind::NestedRepetition,
            ) if self.backtrack_steps > 0 => BacktrackRegex::new(pattern, self.size).map(Some),
            Err(kind) => Err(kind),
        }
    }
}

impl fmt::Debug for BacktrackRegex {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("BacktrackRegex")
            .field("names", &self.names)
            .finish_non_exhaustive()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SIZE: usize = 10 << 20;

    fn groups(pattern: &str, text: &str) -> Option<Vec<Option<String>>> {
        let regex = BacktrackRegex::new(pattern, SIZE).expect("pattern");
        let mut spans = Spans::default();
        let found = regex.find_at(text, 0, &mut spans, &mut 1_000_000);
        found.expect("steps").then(|| {
            (0..regex.group_names().len())
                .map(|group| spans.get(group).map(|(s, e)| text[s..e].to_owned()))
                .collect()
        })
    }

    #[test]
    fn matches_what_the_linear_engine_has_no_syntax_for() {
        let cases: [(&str, &str, &[Option<&str>]); 33] = [
            ("foo(?=bar)", "foobaz foobar", &[Some("foo")]),
            ("^(?=.*b)(?=.*a)", "ab", &[Some("")]),
            ("login(?!.*success)", "login failed", &[Some("login")]),
            (r"(?<=USER=)\w+", "USER=kim", &[Some("kim")]),
            (r"(?<!\d)\d{2}(?!\d)", "123 45", &[Some("45")]),
            ("(?<=ab|c)x", "bx cx", &[Some("x")]),
            ("(?<=a+(b*))c", "aabbc", &[Some("c"), Some("bb")]),
            (
                r"(\w+) \1",
                "a word word",
                &[Some("word word"), Some("word")],
            ),
            (r"(?<w>\w)\k<w>", "abb", &[Some("bb"), Some("b")]),
            (r"(?i)(\w+)-\1", "Ab-aB", &[Some("Ab-aB"), Some("Ab")]),
            (r"(?i)(é)\1", "éÉ", &[Some("éÉ"), Some("é")]),
            (r"^(a|\1b)+$", "aab", &[Some("aab"), Some("ab")]),
            ("(?>a+)b", "aab", &[Some("aab")]),
            ("a++b", "aab", &[Some("aab")]),
            ("a{1,2}+b", "aaab", &[Some("aab")]),
            ("(?=(a+))a", "aaa", &[Some("a"), Some("aaa")]),
            ("(?!(a)b)a", "ac", &[Some("a"), None]),
            ("(?>(a)|b)+?(?=b)", "ab", &[Some("a"), Some("a")]),
            ("(?:(a)|b)*(?=c)", "abc", &[Some("ab"), Some("a")]),
            ("(b?)*(?=c)", "bc", &[Some("b"), Some("")]),
            ("(?:a*)*(?=b)", "aab", &[Some("aa")]),
            ("(a*?)*(?=b)", "b", &[Some(""), Some("")]),
            (r"(b?(?:(.)\1)?)+(?=.)", "ab", &[Some(""), Some(""), None]),
            (r"(?x) a (?= b ) # comment", "ab", &[Some("a")]),
            ("(?i:a)(?=b)", "Ab", &[Some("A")]),
            (r"(?m)^\w+$(?!\z)", "ab\ncd", &[Some("ab")]),
            (r"(?s).(?=.\z)", "a\nb", &[Some("\n")]),
            (r"[]a](?=[^]b])", "]]a", &[Some("]")]),
            (r"[\w&&[^a]](?=\b)", "ab", &[Some("b")]),
            ("[^-](?=[-])", "a-", &[Some("a")]),
            (r"[#-[](?=[\w--[a]])", "+b", &[Some("+")]),
            (r"\p{Greek}+(?= )", "aΩμ ", &[Some("Ωμ")]),
            (r"(?U)a+(?=a)", "aaa", &[Some("a")]),
        ];
        for (pattern, text, expected) in cases {
            let expected: Vec<_> = expected.iter().map(|g| g.map(str::to_owned)).collect();
            assert_eq!(groups(pattern, text), Some(expected), "{pattern} {text:?}");
        }
        for (pattern, text) in [
            ("(?>a+)a", "aaa"),
            ("a++a", "aaa"),
            (r"(\w)\1", "abc"),
            (r"(a)?b\1", "b"),
            ("(?=x|(x))xy(?<=ab)", "xy"),
            ("login(?!.*success)", "login success"),
            ("(?<!a)b", "ab"),
        ] {
            assert_eq!(groups(pattern, text), None, "{pattern} {text:?}");
        }
    }

    /// The inner split fails in an iteration that starts where it is and is
    /// empty, but not in one that started before it.
    #[test]
    fn remembers_nothing_inside_an_iteration_that_may_be_empty() {
        let text = format!("{}b", "a".repeat(150));
        let found = groups(r"(?=(?:a??(?:c|))*(b))a{3}b$", &text);
        assert_eq!(found, Some(vec![Some("aaab".into()), Some("b".into())]));
    }

    #[test]
    fn a_long_search_takes_steps_in_proportion_to_the_text() {
        let steps = |pattern: &str, part: &str, times: usize| {
            let regex = BacktrackRegex::new(pattern, SIZE).expect("pattern");
            let mut steps = u64::MAX;
            let text = part.repeat(times);
            let found = regex.find_at(&text, 0, &mut Spans::default(), &mut steps);
            assert_eq!(found, Ok(false), "{pattern}");
            u64::MAX - steps
        };
        for (pattern, part) in [
            ("(?=.*GET)(?=.*USER)(?=.*HOST)", "GET /a USER=b "),
            ("login(?!.*success)", "login success "),
            ("GET.*GET.*(?!x)HOST", "GET /a "),
            ("(?>a+)b", "aaaa"),
            (r"(?:(?:\w+\s?)+(?=x))", "word "),
        ] {
            let (short, long) = (steps(pattern, part, 1000), steps(pattern, part, 4000));
            assert!(long < short * 5, "{pattern}: {short} then {long}");
        }
    }

    #[test]
    fn rejects_other_syntax() {
        for (pattern, kind) in [
            (r"(?=a)\2(b)", PatternErrorKind::Syntax),
            (r"(?=a)\k<b>", PatternErrorKind::Syntax),
            ("(?=a", PatternErrorKind::Syntax),
            ("(?=a))", PatternErrorKind::Syntax),
            ("(?=*)", PatternErrorKind::Syntax),
            ("(?(1)a|b)", PatternErrorKind::Syntax),
            (r"a\Kb", PatternErrorKind::Syntax),
            ("(?<a>x)(?<a>(?=y))", PatternErrorKind::Syntax),
            ("a**", PatternErrorKind::NestedRepetition),
            ("a+++", PatternErrorKind::NestedRepetition),
        ] {
            let built = BacktrackRegex::new(pattern, SIZE);
            assert_eq!(built.err(), Some(kind), "{pattern}");
        }
        let large = BacktrackRegex::new("(?=(?:(?:ab){1000}){1000})", SIZE);
        assert_eq!(large.err(), Some(PatternErrorKind::Limit));
    }

    #[test]
    fn the_steps_bound_every_search() {
        let text = "a".repeat(1 << 16);
        for pattern in [
            "(?>a+)b",
            "(?=.*a)(?=.*b)",
            r"^(a+)+\1b$",
            "(?<=a+b)a",
            "(?:a*)*(?=b)",
            "(?:(?:a?){50}){50}(?=b)",
        ] {
            let regex = BacktrackRegex::new(pattern, SIZE).expect("pattern");
            let mut steps = 100_000;
            let found = regex.find_at(&text, 0, &mut Spans::default(), &mut steps);
            assert_eq!((found, steps), (Err(StepLimitError), 0), "{pattern}");
        }
    }

    #[test]
    fn decides_whether_the_empty_text_matches() {
        for (pattern, expected) in [
            ("(?=a)", true),
            ("(?<!a)b?", true),
            ("(?=a)a", false),
            ("a++", false),
            ("a*+", true),
            (r"(a)\1", false),
            (r"(a*)\1", true),
            (r"(?:(a)|b)\1", false),
        ] {
            let regex = BacktrackRegex::new(pattern, SIZE).expect("pattern");
            assert_eq!(regex.can_match_empty(), expected, "{pattern}");
        }
    }
}
