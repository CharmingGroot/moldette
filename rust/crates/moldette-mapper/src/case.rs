use std::borrow::Cow;
use std::cmp::Ordering;

use crate::case_tables::{CASE_IGNORABLE, CASED, FINAL_SIGMA, LOWER, UPPER};

pub(crate) fn lowercase(text: Cow<'_, str>) -> Cow<'_, str> {
    convert(text, LOWER, true)
}

pub(crate) fn uppercase(text: Cow<'_, str>) -> Cow<'_, str> {
    convert(text, UPPER, false)
}

fn convert<'a>(
    text: Cow<'a, str>,
    table: &[(char, &'static str)],
    final_sigma: bool,
) -> Cow<'a, str> {
    let Some(first) = text
        .char_indices()
        .find(|&(_, c)| mapping(table, c).is_some())
        .map(|(at, _)| at)
    else {
        return text;
    };
    let mut out = String::with_capacity(text.len());
    out.push_str(text.get(..first).unwrap_or_default());
    for (at, c) in text.get(first..).unwrap_or_default().char_indices() {
        match mapping(table, c) {
            Some(_) if final_sigma && c == FINAL_SIGMA.0 && ends_word(&text, first + at, c) => {
                out.push_str(FINAL_SIGMA.1);
            }
            Some(mapped) => out.push_str(mapped),
            None => out.push(c),
        }
    }
    Cow::Owned(out)
}

fn mapping(table: &[(char, &'static str)], c: char) -> Option<&'static str> {
    table
        .binary_search_by_key(&c, |&(from, _)| from)
        .ok()
        .and_then(|index| table.get(index))
        .map(|&(_, to)| to)
}

/// Final_Sigma of the Unicode Standard, table 3-17: the nearest character
/// before `at` that is not Case_Ignorable is Cased, and the nearest after it
/// is not.
fn ends_word(text: &str, at: usize, c: char) -> bool {
    let not_ignorable = |&c: &char| !within(CASE_IGNORABLE, c);
    let before = text
        .get(..at)
        .unwrap_or_default()
        .chars()
        .rev()
        .find(not_ignorable);
    let after = text
        .get(at + c.len_utf8()..)
        .unwrap_or_default()
        .chars()
        .find(not_ignorable);
    before.is_some_and(|c| within(CASED, c)) && !after.is_some_and(|c| within(CASED, c))
}

fn within(ranges: &[(char, char)], c: char) -> bool {
    ranges
        .binary_search_by(|&(start, end)| {
            if end < c {
                Ordering::Less
            } else if start > c {
                Ordering::Greater
            } else {
                Ordering::Equal
            }
        })
        .is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(code: &str) -> char {
        char::from_u32(u32::from_str_radix(code, 16).expect("hex")).expect("scalar")
    }

    #[test]
    fn tables_are_the_reference_tables() {
        let reference = include_str!("../../../../specification/reference-cases/unicode/case.tsv");
        let (mut lower, mut upper, mut cased, mut ignorable) = (vec![], vec![], vec![], vec![]);
        let mut final_sigma = None;
        for line in reference.lines() {
            let mut fields = line.split(' ');
            let kind = fields.next().expect("kind");
            if kind == "unicode" {
                continue;
            }
            let codes: Vec<char> = fields.map(parse).collect();
            let mapped = || codes.get(1..).expect("mapping").iter().collect::<String>();
            match kind {
                "lower" => lower.push((codes[0], mapped())),
                "upper" => upper.push((codes[0], mapped())),
                "final_sigma" => final_sigma = Some((codes[0], mapped())),
                "cased" => cased.push((codes[0], codes[1])),
                "case_ignorable" => ignorable.push((codes[0], codes[1])),
                other => panic!("unknown line {other}"),
            }
        }
        let owned = |table: &[(char, &str)]| -> Vec<(char, String)> {
            table.iter().map(|&(c, m)| (c, m.to_owned())).collect()
        };
        assert_eq!(owned(LOWER), lower);
        assert_eq!(owned(UPPER), upper);
        assert_eq!(final_sigma, Some((FINAL_SIGMA.0, FINAL_SIGMA.1.to_owned())));
        assert_eq!(CASED, cased.as_slice());
        assert_eq!(CASE_IGNORABLE, ignorable.as_slice());
    }

    #[test]
    fn maps_full_case_with_final_sigma_and_without_language_rules() {
        let cases = [
            ("Example.COM", "example.com", "EXAMPLE.COM"),
            ("straße", "straße", "STRASSE"),
            ("ẞ", "ß", "ẞ"),
            ("İstanbul", "i\u{307}stanbul", "İSTANBUL"),
            ("ŉ", "ŉ", "\u{2bc}N"),
            ("ﬀ", "ﬀ", "FF"),
            ("ΟΔΟΣ", "οδος", "ΟΔΟΣ"),
            ("ΟΔΟΣ.", "οδος.", "ΟΔΟΣ."),
            ("ΟΔΟΣ'Α", "οδοσ'α", "ΟΔΟΣ'Α"),
            ("Σ", "σ", "Σ"),
            (" Σ ", " σ ", " Σ "),
            ("AΣ'", "aς'", "AΣ'"),
            ("ǅ", "ǆ", "Ǆ"),
            ("ı i", "ı i", "I I"),
            ("日本語 123", "日本語 123", "日本語 123"),
            ("", "", ""),
        ];
        for (text, lower, upper) in cases {
            assert_eq!(lowercase(Cow::Borrowed(text)), lower, "{text}");
            assert_eq!(uppercase(Cow::Borrowed(text)), upper, "{text}");
        }
    }

    #[test]
    fn keeps_a_text_without_mappings_borrowed() {
        assert!(matches!(
            lowercase(Cow::Borrowed("abc 123")),
            Cow::Borrowed(_)
        ));
        assert!(matches!(
            uppercase(Cow::Borrowed("ABC 123")),
            Cow::Borrowed(_)
        ));
    }
}
