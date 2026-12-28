use crate::parser::{Literal, NamedValue, Operator, Syntax, SyntaxKind, parse};

/// What a check of a configuration needs to know about an expression, from
/// its text alone.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ExpressionReads {
    fields: Vec<String>,
    texts: Vec<String>,
    tested: Vec<String>,
    timestamp_formats: Vec<TimestampFormats>,
    has_field_fallback: bool,
}

/// The arguments of a `timestamp` function with `formats`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TimestampFormats {
    pub formats: Vec<String>,
    pub offset: Option<String>,
    pub time_zone: Option<String>,
}

impl ExpressionReads {
    /// `None` for a text that is not written in the syntax of expressions. The
    /// types are not checked.
    pub fn of(text: &str) -> Option<Self> {
        let root = parse(text).ok()?;
        let mut reads = Self {
            has_field_fallback: has_field_fallback(&root),
            ..Self::default()
        };
        reads.add(root);
        Some(reads)
    }

    /// The fields it names, each once, in the order of the text.
    pub fn fields(&self) -> &[String] {
        &self.fields
    }

    /// The fields whose text it reads, which are those it names outside
    /// `exists`.
    pub fn texts(&self) -> &[String] {
        &self.texts
    }

    /// The fields it names in `exists`.
    pub fn tested(&self) -> &[String] {
        &self.tested
    }

    pub fn timestamp_formats(&self) -> &[TimestampFormats] {
        &self.timestamp_formats
    }

    /// Whether the expression is `a ?? b`, or a chain of `??`, in which a
    /// value before the last is a field. The text of the field is then the
    /// value, whatever it converts to.
    pub fn has_field_fallback(&self) -> bool {
        self.has_field_fallback
    }

    fn add(&mut self, syntax: Syntax) {
        match syntax.kind {
            SyntaxKind::Literal(_) => {}
            SyntaxKind::Field(name) => {
                push_once(&mut self.texts, &name);
                push_once(&mut self.fields, &name);
            }
            SyntaxKind::Not(operand) | SyntaxKind::Negate(operand) | SyntaxKind::In(operand, _) => {
                self.add(*operand);
            }
            SyntaxKind::Binary { left, right, .. } => {
                self.add(*left);
                self.add(*right);
            }
            SyntaxKind::Chain { first, rest, .. } => {
                self.add(*first);
                for (_, condition) in rest {
                    self.add(condition);
                }
            }
            SyntaxKind::Call {
                name,
                arguments,
                named,
            } => {
                for argument in arguments {
                    match argument.kind {
                        SyntaxKind::Field(field) if name == "exists" => {
                            push_once(&mut self.tested, &field);
                            push_once(&mut self.fields, &field);
                        }
                        _ => self.add(argument),
                    }
                }
                let mut timestamp = TimestampFormats::default();
                for argument in named {
                    match (argument.name.as_str(), argument.value) {
                        ("formats", NamedValue::List(items)) => {
                            timestamp.formats = items.into_iter().filter_map(text).collect();
                        }
                        ("offset", NamedValue::Literal(offset)) => timestamp.offset = text(offset),
                        ("time_zone", NamedValue::Literal(name)) => {
                            timestamp.time_zone = text(name);
                        }
                        _ => {}
                    }
                }
                if !timestamp.formats.is_empty() {
                    self.timestamp_formats.push(timestamp);
                }
            }
        }
    }
}

fn text(literal: Literal) -> Option<String> {
    match literal {
        Literal::Text(text) => Some(text),
        _ => None,
    }
}

fn push_once(names: &mut Vec<String>, name: &str) {
    if !names.iter().any(|known| known == name) {
        names.push(name.to_owned());
    }
}

fn has_field_fallback(syntax: &Syntax) -> bool {
    let mut current = syntax;
    let mut is_last = true;
    loop {
        match &current.kind {
            SyntaxKind::Binary {
                operator: Operator::Coalesce,
                left,
                right,
            } => {
                if !is_last && matches!(right.kind, SyntaxKind::Field(_)) {
                    return true;
                }
                is_last = false;
                current = left;
            }
            SyntaxKind::Field(_) => return !is_last,
            _ => return false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn reads(text: &str) -> ExpressionReads {
        ExpressionReads::of(text).expect("valid syntax")
    }

    #[test]
    fn names_fields_once_and_apart_from_exists() {
        let reads = reads("if(exists(note), int(qty) + int(qty), 0) ?? int(`order id`)");
        assert_eq!(reads.fields(), ["note", "qty", "order id"]);
        assert_eq!(reads.texts(), ["qty", "order id"]);
        assert_eq!(ExpressionReads::of("qty +"), None);
    }

    #[test]
    fn finds_a_field_before_the_last_of_a_fallback() {
        for text in ["a ?? b", "a ?? \"0\"", "trim(a) ?? b ?? c", "a ?? b ?? c"] {
            assert!(reads(text).has_field_fallback(), "{text}");
        }
        for text in ["a", "trim(a) ?? b", "int(a) ?? int(b)", "trim(a ?? b)"] {
            assert!(!reads(text).has_field_fallback(), "{text}");
        }
    }

    #[test]
    fn collects_timestamp_formats() {
        let reads = reads(
            r#"timestamp(a, formats=["[year]", "[unix_timestamp]"], year=2024, time_zone="Asia/Seoul")"#,
        );
        let expected = TimestampFormats {
            formats: vec!["[year]".into(), "[unix_timestamp]".into()],
            offset: None,
            time_zone: Some("Asia/Seoul".into()),
        };
        assert_eq!(reads.timestamp_formats(), [expected]);
    }
}
