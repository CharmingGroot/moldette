//! For each pattern, whether moldette accepts it, with the kind of the
//! error when it does not (#194), whether it can match the empty text (#209)
//! or matches in every text (#324) when it does, and the capture groups of the
//! first match in each input.
//! Other implementations compare their matches with this output.

use moldette_core::{PatternErrorKind, can_match_empty, check_pattern, matches_every_text};
use regex::Regex;

use crate::json;

const INPUTS: &[&str] = &[
    "",
    "abc",
    "ABC abc 123",
    "foo bar\nbaz qux\n",
    "line1\r\nline2\r\n",
    "a1b22c333",
    "Kelvin K and k, sharp ß ẞ, sigma Σσς",
    "١٢٣ arabic-indic and ٤٥ and 0x1F",
    "nbsp\u{a0}here\u{2003}em\u{3000}ideo",
    "café naïve Ωμέγα Привет 日本語 ひらがな",
    "snake_case kebab-case CamelCase",
    "emoji 😀 and 𝔘𝔫𝔦𝔠𝔬𝔡𝔢",
    "tab\there\u{b}vt\u{c}ff",
    "[brackets] {braces} (parens) $dollar ^caret .dot",
    "2026-12-04T05:58:46Z GET /index.html 200",
    "key=value; other=thing",
];

const PATTERNS: &[&str] = &[
    // literals and escapes
    "abc",
    "a.c",
    "a\\.c",
    "\\x41",
    "\\x{1F600}",
    "\\u00e9",
    "\\U0001D518",
    "\\t",
    "\\n",
    "\\a\\f\\v",
    "\\#",
    "\\-",
    "\\~",
    "\\&",
    "\\ ",
    "\\%",
    "\\<",
    "\\q",
    "\\1",
    "\\0",
    "\\8",
    "(?P<w>a)\\k<w>",
    "(?P<w>a)\\k'w'",
    "(?P<w>a)\\k{w}",
    "(a)\\g1",
    "[\\k<w>]",
    "\\k",
    "\\kw",
    "\\g",
    "\\gw",
    "\\x{110000}",
    "\\x{D800}",
    "\\x{}",
    "\\xG1",
    "\\u{41}",
    // anchors
    "^abc",
    "abc$",
    "^$",
    "\\Afoo",
    "qux\\n\\z",
    "(?m)^\\w+$",
    "(?m)^",
    "(?m)$",
    "(?s)baz.qux",
    "baz.qux",
    "(?R)(?m)^line",
    "(?R).+",
    "\\b\\w+\\b",
    "(?-u:\\b)\\w+(?-u:\\b)",
    "(?-u:\\B)",
    "\\b{start}",
    "\\<",
    // classes
    "[abc]+",
    "[^abc]+",
    "[a-c]+",
    "[z-a]",
    "[]a]+",
    "[^]a]",
    "[-a]+",
    "[a-]+",
    "[a\\-z]+",
    "[\\[\\]]+",
    "[[:alpha:]]+",
    "[[:^alpha:]]+",
    "[[:loower:]]+",
    "[[:word:][:punct:]]+",
    "[\\d.]+",
    "[^\\W\\d]+",
    "[a-z&&[^aeiou]]+",
    "[\\w--\\d]+",
    "[a-c~~b-d]+",
    "[[a-c][x-z]]+",
    "[a[^b]]",
    "[&&a]",
    "[a&&]",
    "[\\b]",
    "[\\A]",
    "[a",
    "a]",
    "[\\p{Greek}\\d]+",
    "[^\\x00-\\x{10FFFF}]",
    "[\\x00-\\x{10FFFF}]",
    // perl classes
    "\\d+",
    "\\D+",
    "\\s+",
    "\\S+",
    "\\w+",
    "\\W+",
    "(?-u)\\d+",
    "(?-u)\\w+",
    "(?-u)\\s+",
    "(?-u)\\D",
    "(?-u)[^a]",
    "(?-u).",
    "(?-u)\\xFF",
    "(?-u)\\x41+",
    "(?-u)é",
    "(?-u)[é]",
    "(?-u)\\p{L}",
    // Unicode classes
    "\\p{L}+",
    "\\pL+",
    "\\PL+",
    "\\p{Lu}+",
    "\\p{Greek}+",
    "\\p{sc=Cyrillic}+",
    "\\p{scx=Hira}+",
    "\\p{Script_Extensions=Hiragana}+",
    "\\p{gc=Nd}+",
    "\\p{General_Category=Decimal_Number}+",
    "\\p{Nd}+",
    "\\p{N}+",
    "\\p{Alphabetic}+",
    "\\p{White_Space}+",
    "\\p{Han}+",
    "\\p{Emoji}+",
    "\\p{age=3.0}+",
    "\\p{Age:6.1}",
    "\\p{gcb=CR}",
    "\\p{wb=ALetter}+",
    "\\p{sb=Upper}+",
    "\\p{Greek!=Greek}",
    "\\p{sc!=Latin}+",
    "\\p{ Is_Lu }+",
    "\\p{isc}",
    "\\p{any}+",
    "\\p{assigned}+",
    "\\p{ascii}+",
    "\\p{Cn}",
    "\\p{LC}+",
    "\\p{cf}",
    "\\p{sc}+",
    "\\p{Foo}",
    "\\p{sc=Foo}",
    "\\p{Script}",
    "\\p{Bidi_Class=L}",
    "\\p\\d",
    // case insensitivity
    "(?i)abc",
    "(?i)k",
    "(?i)K",
    "(?i)ß",
    "(?i)σ",
    "(?i)[a-c]+",
    "(?i)[^a-z]+",
    "(?i)\\p{Lu}+",
    "(?i:a)bc",
    "a(?i)bc",
    "(?i)a(?-i)bc",
    "(?i-u)k+",
    "(?-u)(?i)k",
    "(?i)[k&&K]",
    "(?i)\\w+",
    // groups and captures
    "(a)(b)?(c)",
    "(?:ab)+",
    "(?P<year>\\d{4})-(?P<rest>.*)",
    "(?<k>\\w+)=(?<v>\\w+)",
    "(?P<a.b[0]>x)",
    "(?P<1a>x)",
    "(?P<>x)",
    "(?P<a>x)(?P<a>y)",
    "(?P<a",
    "()",
    "(|a)",
    "(a|)",
    "a|b|",
    "|",
    "((a))",
    "(?=a)",
    "(?!a)",
    "(?<=a)",
    "(?<!a)",
    "(?P=a)",
    "(a",
    "a)",
    "(?",
    "(?)",
    "(?:)",
    "(?i)",
    "(?i-)",
    "(?--i)",
    "(?ii)",
    "(?z)",
    "(?x) a b c # comment\n",
    "(?x)[ a b ]+",
    "(?x)a{ 2 , 3 }",
    "(?x)\\x 4 1",
    // repetition
    "a*",
    "a+?",
    "a{2}",
    "a{2,}",
    "a{2,3}",
    "a{3,2}",
    "a{,3}",
    "a{",
    "{",
    "a{1001}",
    "a{1000}",
    "*",
    "a**",
    "a++a",
    "a*+",
    "a?+",
    "a{2}+",
    "(a+)+",
    "x|(b(c++))",
    "(?>a+)b",
    "a{ 2 }",
    "(?U)a+",
    "(?U)a+?",
    "\\d{2,3}?",
    "a{4294967296}",
    "(?:(?:(?:a{10}){10}){10})",
    // empty matches
    "a{0}",
    "a{0,2}b",
    "a|",
    "(?:a|b*)c",
    "(?:a|b*)c?",
    "[^\\s\\S]*",
    "[^\\s\\S]",
    "(?i)(?-i)",
    "\\A\\z",
    // matches in every text
    "disk|",
    "^.*",
    ".*$",
    "^.*$",
    "\\Ax*",
    "x?\\z",
    "(?:^)+",
    "^disk|$",
    "x*(?-u:\\b)",
    "(?-u:\\B)|x",
];

/// Patterns at and past the nest limit of the parser, 250.
fn nested() -> Vec<String> {
    let groups = |n: usize| format!("{}a{}", "(".repeat(n), ")".repeat(n));
    let classes = |n: usize| format!("{}a{}", "[".repeat(n), "]".repeat(n));
    vec![groups(250), groups(251), classes(124), classes(125)]
}

pub(crate) fn write() {
    let nested = nested();
    for pattern in PATTERNS
        .iter()
        .copied()
        .chain(nested.iter().map(String::as_str))
    {
        match compile(pattern) {
            Err(kind) => println!("P\t{}\terror {}", json(pattern), kind_name(kind)),
            Ok(regex) => {
                let empty = if matches_every_text(pattern) {
                    "every"
                } else if can_match_empty(pattern) {
                    "empty"
                } else {
                    "nonempty"
                };
                println!("P\t{}\tok\t{empty}", json(pattern));
                for input in INPUTS {
                    let captures = regex.captures(input).map(|caps| {
                        caps.iter()
                            .map(|m| m.map(|m| m.as_str().to_owned()))
                            .collect::<Vec<_>>()
                    });
                    println!(
                        "I\t{}\t{}",
                        json(input),
                        serde_json::to_string(&captures).expect("captures as JSON")
                    );
                }
            }
        }
    }
}

fn compile(pattern: &str) -> Result<Regex, PatternErrorKind> {
    check_pattern(pattern)?;
    Regex::new(pattern).map_err(|err| match err {
        regex::Error::CompiledTooBig(_) => PatternErrorKind::Limit,
        _ => PatternErrorKind::Syntax,
    })
}

pub(crate) fn kind_name(kind: PatternErrorKind) -> &'static str {
    match kind {
        PatternErrorKind::Syntax => "syntax",
        PatternErrorKind::LookAround => "look_around",
        PatternErrorKind::Backreference => "backreference",
        PatternErrorKind::AtomicGroup => "atomic_group",
        PatternErrorKind::NestedRepetition => "nested_repetition",
        PatternErrorKind::Limit => "limit",
        _ => "other",
    }
}
