use std::borrow::Cow;
use std::iter;

use moldette_core::{Malformed, SpecError};

use crate::text::{array_index, without_line_break};

const QUOTE: char = '"';

#[derive(Debug, Clone)]
pub(crate) struct DelimitedColumns {
    delimiter: char,
    names: Vec<String>,
    targets: Vec<(usize, usize)>,
}

impl DelimitedColumns {
    /// `names` are the names of the columns; without them, a path is the
    /// number of a column.
    pub(crate) fn new(
        delimiter: char,
        paths: &[String],
        names: &[String],
    ) -> Result<Self, SpecError> {
        if matches!(delimiter, QUOTE | '\n' | '\r') {
            return Err(SpecError::InvalidArgument {
                name: "delimiter".into(),
                value: delimiter.into(),
            });
        }
        if let Some((_, name)) = names
            .iter()
            .enumerate()
            .find(|(i, name)| name.is_empty() || names.iter().take(*i).any(|other| other == *name))
        {
            return Err(SpecError::InvalidArgument {
                name: "columns".into(),
                value: name.clone(),
            });
        }
        let column = |path: &String| {
            if names.is_empty() {
                array_index(path)
            } else {
                names.iter().position(|name| name == path)
            }
        };
        let mut targets = paths
            .iter()
            .enumerate()
            .map(|(field, path)| {
                column(path)
                    .map(|index| (index, field))
                    .ok_or_else(|| SpecError::InvalidPath(path.clone()))
            })
            .collect::<Result<Vec<_>, _>>()?;
        targets.sort_by_key(|&(column, _)| column);
        Ok(Self {
            delimiter,
            names: names.to_vec(),
            targets,
        })
    }

    /// Compares the columns of `raw` with the names and returns the columns
    /// after the last name.
    pub(crate) fn check_header(&self, raw: &str) -> Result<Vec<String>, Malformed> {
        if self.names.is_empty() {
            return Ok(Vec::new());
        }
        let mut columns = Vec::new();
        let mut rest = Some(without_line_break(raw));
        while let Some(text) = rest {
            let (column, next) = self.split_column(text)?;
            columns.push(column);
            rest = next;
        }
        for (i, name) in self.names.iter().enumerate() {
            match columns.get(i) {
                Some(column) if column == name => {}
                Some(column) => {
                    return Err(Malformed::new(format!(
                        "header column {i} is `{column}`, not `{name}`"
                    )));
                }
                None => {
                    return Err(Malformed::new(format!(
                        "the header has no column {i}, `{name}`"
                    )));
                }
            }
        }
        Ok(columns
            .into_iter()
            .skip(self.names.len())
            .map(Cow::into_owned)
            .collect())
    }

    pub(crate) fn find<'a>(
        &self,
        raw: &'a str,
        values: &mut [Option<Cow<'a, str>>],
    ) -> Result<(), Malformed> {
        let mut targets = self.targets.iter().peekable();
        let mut rest = Some(without_line_break(raw));
        for column in 0.. {
            let Some(text) = rest else { break };
            let (value, next) = self.split_column(text)?;
            let mut fields =
                iter::from_fn(|| targets.next_if(|&&(c, _)| c == column).map(|&(_, f)| f));
            if let Some(first) = fields.next() {
                for field in fields {
                    if let Some(slot) = values.get_mut(field) {
                        *slot = Some(value.clone());
                    }
                }
                if let Some(slot) = values.get_mut(first) {
                    *slot = Some(value);
                }
            }
            rest = next;
        }
        Ok(())
    }

    fn split_column<'a>(
        &self,
        text: &'a str,
    ) -> Result<(Cow<'a, str>, Option<&'a str>), Malformed> {
        let quoted = match text.as_bytes().first() {
            Some(b'"') => text.strip_prefix(QUOTE),
            Some(b' ' | b'\t') => self.without_blanks(text).strip_prefix(QUOTE),
            _ => None,
        };
        if let Some(quoted) = quoted {
            return self.split_quoted(quoted);
        }
        Ok(match text.split_once(self.delimiter) {
            Some((value, next)) => (Cow::Borrowed(value), Some(next)),
            None => (Cow::Borrowed(text), None),
        })
    }

    /// The column after its opening quote.
    fn split_quoted<'a>(
        &self,
        quoted: &'a str,
    ) -> Result<(Cow<'a, str>, Option<&'a str>), Malformed> {
        let (value, after) = unquote(quoted)?;
        let after = self.without_blanks(after);
        if after.is_empty() {
            return Ok((value, None));
        }
        after
            .strip_prefix(self.delimiter)
            .map(|next| (value, Some(next)))
            .ok_or_else(|| Malformed::new("text follows a closing quote"))
    }

    /// `text` without the spaces and tabs at its start that are not the
    /// delimiter.
    fn without_blanks<'a>(&self, text: &'a str) -> &'a str {
        text.trim_start_matches(|c| matches!(c, ' ' | '\t') && c != self.delimiter)
    }
}

fn unquote(quoted: &str) -> Result<(Cow<'_, str>, &str), Malformed> {
    let mut unescaped: Option<String> = None;
    let mut rest = quoted;
    loop {
        let (text, after) = rest
            .split_once(QUOTE)
            .ok_or_else(|| Malformed::new("quoted field is not closed"))?;
        match after.strip_prefix(QUOTE) {
            Some(next) => {
                let buffer = unescaped.get_or_insert_with(String::new);
                buffer.push_str(text);
                buffer.push(QUOTE);
                rest = next;
            }
            None => {
                let value = match unescaped {
                    Some(mut buffer) => {
                        buffer.push_str(text);
                        Cow::Owned(buffer)
                    }
                    None => Cow::Borrowed(text),
                };
                return Ok((value, after));
            }
        }
    }
}
