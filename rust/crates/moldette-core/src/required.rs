use std::borrow::Cow;

use regex_syntax::hir::{Class, Hir, HirKind};

/// The texts a match of `pattern` has to contain: every match holds, for each
/// list, at least one of its texts, when the case of ASCII letters is ignored
/// and both sides are passed through [`fold_letters`]. Empty when the pattern
/// has no such text or does not parse (#316).
pub fn required_texts(pattern: &str) -> Vec<Vec<String>> {
    regex_syntax::parse(pattern)
        .map(|hir| required(&hir))
        .unwrap_or_default()
}

/// Writes U+017F as `s` and U+212A as `k`, the two characters that a
/// case-insensitive pattern takes for an ASCII letter.
pub fn fold_letters(text: &str) -> Cow<'_, str> {
    if text.is_ascii() || !text.contains(['\u{17f}', '\u{212a}']) {
        return Cow::Borrowed(text);
    }
    Cow::Owned(text.replace('\u{17f}', "s").replace('\u{212a}', "k"))
}

fn required(hir: &Hir) -> Vec<Vec<String>> {
    if let Some(text) = text(hir) {
        return vec![vec![text]];
    }
    match hir.kind() {
        HirKind::Capture(capture) => required(&capture.sub),
        HirKind::Repetition(repetition) if repetition.min > 0 => required(&repetition.sub),
        HirKind::Alternation(branches) => {
            let longest = |branch| {
                required(branch)
                    .into_iter()
                    .max_by_key(|texts| texts.iter().map(String::len).min())
            };
            match branches.iter().map(longest).collect::<Option<Vec<_>>>() {
                Some(texts) => vec![texts.concat()],
                None => Vec::new(),
            }
        }
        HirKind::Concat(parts) => {
            let mut lists = Vec::new();
            let mut joined = String::new();
            for part in parts {
                if let Some(text) = text(part) {
                    joined.push_str(&text);
                    continue;
                }
                if !joined.is_empty() {
                    lists.push(vec![std::mem::take(&mut joined)]);
                }
                lists.extend(required(part));
            }
            if !joined.is_empty() {
                lists.push(vec![joined]);
            }
            lists
        }
        _ => Vec::new(),
    }
}

/// The text of a literal, or the letter of a class that holds only its cases.
fn text(hir: &Hir) -> Option<String> {
    match hir.kind() {
        HirKind::Literal(literal) => std::str::from_utf8(&literal.0)
            .ok()
            .map(|text| fold_letters(text).to_ascii_lowercase()),
        HirKind::Class(Class::Unicode(class)) => {
            one_letter(class.iter().flat_map(|range| range.start()..=range.end()))
        }
        HirKind::Class(Class::Bytes(class)) => one_letter(
            class
                .iter()
                .flat_map(|range| range.start()..=range.end())
                .map(char::from),
        ),
        _ => None,
    }
}

fn one_letter(chars: impl Iterator<Item = char>) -> Option<String> {
    let mut letters = chars.map(|c| match c {
        '\u{17f}' => 's',
        '\u{212a}' => 'k',
        _ => c.to_ascii_lowercase(),
    });
    let letter = letters.next().filter(char::is_ascii_lowercase)?;
    letters
        .all(|other| other == letter)
        .then(|| letter.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lists_the_texts_every_match_contains() {
        let cases: [(&str, &[&[&str]]); 18] = [
            ("disk failed", &[&["disk failed"]]),
            ("(?i)Disk Failed", &[&["disk failed"]]),
            (
                r"disk\s+(?:a7)+\s*failed",
                &[&["disk"], &["a7"], &["failed"]],
            ),
            (
                "(?i)disk.*(full|low|OK)",
                &[&["disk"], &["full", "low", "ok"]],
            ),
            ("order (paid|open)? late", &[&["order "], &[" late"]]),
            ("^order-[0-9]{3}$", &[&["order-"]]),
            ("(order|[0-9]+) late", &[&[" late"]]),
            ("(a.*bcd|ef.*g)", &[&["bcd", "ef"]]),
            ("[Kk]ey", &[&["key"]]),
            ("(?-u)(?i)key", &[&["key"]]),
            ("[ab]c", &[&["c"]]),
            ("결제 실패", &[&["결제 실패"]]),
            ("(?i)é late", &[&[" late"]]),
            ("di\u{17f}\u{212a}", &[&["disk"]]),
            (r"\d+", &[]),
            ("x?", &[]),
            ("", &[]),
            ("(", &[]),
        ];
        for (pattern, texts) in cases {
            assert_eq!(required_texts(pattern), texts, "{pattern}");
        }
    }

    #[test]
    fn folds_only_the_letters_that_match_an_ascii_letter() {
        assert!(matches!(fold_letters("disk"), Cow::Borrowed("disk")));
        assert!(matches!(fold_letters("결제"), Cow::Borrowed("결제")));
        assert_eq!(fold_letters("di\u{17f}\u{212a} É"), "disk É");
    }
}
