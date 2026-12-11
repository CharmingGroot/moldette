/// A piece of the `template` of a rule (#209).
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum TemplatePiece {
    /// Text written as is, with `{{` and `}}` read as one brace.
    Text(String),
    /// The text of the parser field of this name, written `{name}`.
    Field(String),
}

/// Splits `template` into text and field references, or `None` when a `{`
/// has no closing `}`, a name is empty or holds a `{`, or a `}` stands alone.
pub fn parse_template(template: &str) -> Option<Vec<TemplatePiece>> {
    let mut pieces = Vec::new();
    let mut text = String::new();
    scan(template, |part| match part {
        Part::Text(part) => text.push_str(part),
        Part::Brace(brace) => text.push(brace),
        Part::Field(name) => {
            if !text.is_empty() {
                pieces.push(TemplatePiece::Text(std::mem::take(&mut text)));
            }
            pieces.push(TemplatePiece::Field(name.to_owned()));
        }
    })?;
    if !text.is_empty() {
        pieces.push(TemplatePiece::Text(text));
    }
    Some(pieces)
}

/// The names of the fields `template` references, in order, or `None` when
/// [`parse_template`] rejects it.
pub fn template_fields(template: &str) -> Option<Vec<&str>> {
    let mut fields = Vec::new();
    scan(template, |part| {
        if let Part::Field(name) = part {
            fields.push(name);
        }
    })?;
    Some(fields)
}

enum Part<'t> {
    Text(&'t str),
    Brace(char),
    Field(&'t str),
}

fn scan<'t>(template: &'t str, mut visit: impl FnMut(Part<'t>)) -> Option<()> {
    let mut rest = template;
    while let Some(at) = rest.find(['{', '}']) {
        visit(Part::Text(rest.get(..at)?));
        let brace = if rest.get(at..)?.starts_with('{') {
            '{'
        } else {
            '}'
        };
        let after = rest.get(at + 1..)?;
        if let Some(tail) = after.strip_prefix(brace) {
            visit(Part::Brace(brace));
            rest = tail;
            continue;
        }
        if brace == '}' {
            return None;
        }
        let (name, tail) = after.split_once('}')?;
        if name.is_empty() || name.contains('{') {
            return None;
        }
        visit(Part::Field(name));
        rest = tail;
    }
    visit(Part::Text(rest));
    Some(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splits_text_and_field_references() {
        let text = |text: &str| TemplatePiece::Text(text.into());
        let field = |name: &str| TemplatePiece::Field(name.into());
        let cases = [
            (
                "{date}T{time}",
                Some(vec![field("date"), text("T"), field("time")]),
            ),
            ("{{{a}}}", Some(vec![text("{"), field("a"), text("}")])),
            ("{{a}}", Some(vec![text("{a}")])),
            ("plain", Some(vec![text("plain")])),
            ("", Some(vec![])),
            ("{a.b-c}", Some(vec![field("a.b-c")])),
            ("{a", None),
            ("{}", None),
            ("a}", None),
            ("{a}}", None),
            ("{a{b}", None),
        ];
        for (template, expected) in cases {
            let names = expected.as_ref().map(|pieces| {
                pieces
                    .iter()
                    .filter_map(|piece| match piece {
                        TemplatePiece::Field(name) => Some(name.as_str()),
                        TemplatePiece::Text(_) => None,
                    })
                    .collect::<Vec<_>>()
            });
            assert_eq!(template_fields(template), names, "{template}");
            assert_eq!(parse_template(template), expected, "{template}");
        }
    }
}
