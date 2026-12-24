use moldette_core::{ExpressionError, ExpressionErrorKind};

#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Token {
    Name(String),
    /// A field name in backticks.
    Quoted(String),
    Text(String),
    /// The digits of an integer, whose range depends on the `-` before it.
    Integer(u64),
    Decimal(f64),
    Symbol(&'static str),
}

/// Longer symbols come before those they start with.
const SYMBOLS: [&str; 23] = [
    "??", "&&", "||", "==", "!=", "<=", ">=", "<", ">", "+", "-", "*", "/", "%", "!", "(", ")",
    "[", "]", ",", "=", "&", "|",
];

pub(crate) fn syntax(message: impl Into<String>, offset: usize) -> ExpressionError {
    ExpressionError::new(ExpressionErrorKind::Syntax, message, offset)
}

/// The tokens of the text with their byte offsets.
pub(crate) fn tokens(text: &str) -> Result<Vec<(usize, Token)>, ExpressionError> {
    let mut tokens = Vec::new();
    let mut at = 0;
    while let Some(rest) = text.get(at..)
        && let Some(first) = rest.chars().next()
    {
        if matches!(first, ' ' | '\t' | '\n' | '\r') {
            at += 1;
            continue;
        }
        let (token, length) = token(rest, first, at)?;
        tokens.push((at, token));
        at += length;
    }
    Ok(tokens)
}

fn token(rest: &str, first: char, at: usize) -> Result<(Token, usize), ExpressionError> {
    if let Some(quote) = rest.strip_prefix('r').and_then(|rest| rest.chars().next())
        && matches!(quote, '"' | '\'')
    {
        let body = rest.get(2..).unwrap_or_default();
        let end = body.find(quote).ok_or_else(|| unclosed(quote, at))?;
        let raw = body.get(..end).unwrap_or_default();
        return Ok((Token::Text(raw.to_owned()), end + 3));
    }
    match first {
        '"' | '\'' => quoted(rest, first, at).map(|(text, length)| (Token::Text(text), length)),
        '`' => match quoted(rest, first, at)? {
            (name, _) if name.is_empty() => Err(syntax("a field name is empty", at)),
            (name, length) => Ok((Token::Quoted(name), length)),
        },
        '0'..='9' => number(rest, at),
        '_' | 'a'..='z' | 'A'..='Z' => {
            let length = rest.find(|c| !is_name(c)).unwrap_or(rest.len());
            let name = rest.get(..length).unwrap_or_default();
            Ok((Token::Name(name.to_owned()), length))
        }
        _ => (SYMBOLS.iter())
            .find(|symbol| rest.starts_with(**symbol))
            .map(|symbol| (Token::Symbol(symbol), symbol.len()))
            .ok_or_else(|| unexpected(first, at)),
    }
}

fn is_name(c: char) -> bool {
    c == '_' || c.is_ascii_alphanumeric()
}

fn unexpected(c: char, at: usize) -> ExpressionError {
    let message = if c.is_alphanumeric() {
        format!("unexpected `{c}`; write a field name with other characters in backticks")
    } else {
        format!("unexpected `{c}`")
    };
    syntax(message, at)
}

fn unclosed(quote: char, at: usize) -> ExpressionError {
    syntax(format!("no closing `{quote}`"), at)
}

/// The text between the quotes at the start of `rest`, and the length with
/// both quotes.
fn quoted(rest: &str, quote: char, at: usize) -> Result<(String, usize), ExpressionError> {
    let mut text = String::new();
    let mut characters = rest.char_indices().skip(1);
    while let Some((i, c)) = characters.next() {
        if c == quote {
            return Ok((text, i + 1));
        }
        if c != '\\' {
            text.push(c);
            continue;
        }
        let Some((_, escaped)) = characters.next() else {
            break;
        };
        text.push(match escaped {
            '\\' | '"' | '\'' | '`' => escaped,
            'n' => '\n',
            'r' => '\r',
            't' => '\t',
            'u' => {
                let digits = rest.get(i + 2..).and_then(|rest| rest.strip_prefix('{'));
                let digits = digits.and_then(|rest| rest.split_once('}'));
                let (length, c) = digits
                    .and_then(|(digits, _)| Some((digits.len(), scalar(digits)?)))
                    .ok_or_else(|| {
                        let message = "`\\u` needs one to six hex digits of a character in braces, as in `\\u{41}`";
                        syntax(message, at + i)
                    })?;
                characters.nth(length + 1);
                c
            }
            _ => {
                let message = format!(
                    "unknown escape `\\{escaped}`; write a pattern as `r\"...\"` and a backslash as `\\\\`"
                );
                return Err(syntax(message, at + i));
            }
        });
    }
    Err(unclosed(quote, at))
}

fn scalar(digits: &str) -> Option<char> {
    let is_hex = digits.bytes().all(|digit| digit.is_ascii_hexdigit());
    (is_hex && digits.len() <= 6)
        .then(|| u32::from_str_radix(digits, 16).ok())
        .flatten()
        .and_then(char::from_u32)
}

fn number(rest: &str, at: usize) -> Result<(Token, usize), ExpressionError> {
    let bytes = rest.as_bytes();
    let is_digit = |i: usize| bytes.get(i).is_some_and(u8::is_ascii_digit);
    let digits_from = |start: usize| (start..).find(|&i| !is_digit(i)).unwrap_or(start);
    let integer_end = digits_from(0);
    let mut end = integer_end;
    if bytes.get(end) == Some(&b'.') && is_digit(end + 1) {
        end = digits_from(end + 1);
    }
    if matches!(bytes.get(end), Some(b'e' | b'E')) {
        let sign = usize::from(matches!(bytes.get(end + 1), Some(b'+' | b'-')));
        if is_digit(end + 1 + sign) {
            end = digits_from(end + 1 + sign);
        }
    }
    let text = rest.get(..end).unwrap_or_default();
    if bytes.first() == Some(&b'0') && integer_end > 1 {
        return Err(syntax("a number does not start with `0`", at));
    }
    if let Some(next) = rest.get(end..).and_then(|rest| rest.chars().next())
        && (is_name(next) || next == '.')
    {
        return Err(syntax(
            format!("unexpected `{next}` after a number"),
            at + end,
        ));
    }
    let token = if end == integer_end {
        text.parse().ok().map(Token::Integer)
    } else {
        text.parse()
            .ok()
            .filter(|value: &f64| value.is_finite())
            .map(Token::Decimal)
    };
    token
        .map(|token| (token, end))
        .ok_or_else(|| syntax("the number is out of range", at))
}
