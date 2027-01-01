use std::borrow::Cow;

use moldette_core::{FieldRecord, SpecError, TemplatePiece, parse_template};
use moldette_expr::Memo;

use crate::kept::Kept;
use crate::op::invalid_argument;
use crate::recorder::Recorder;

/// Where a rule or a classifier takes its text from.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub(crate) enum Source {
    Field(String),
    Coalesce(Vec<String>),
    Const(String),
    Template(String),
}

impl Source {
    /// The pieces of a template; empty for another source.
    pub(crate) fn compile(&self) -> Result<Vec<TemplatePiece>, SpecError> {
        match self {
            Self::Coalesce(from) if from.is_empty() => Err(invalid_argument("coalesce.from", "")),
            Self::Template(template) => {
                parse_template(template).ok_or_else(|| invalid_argument("template", template))
            }
            _ => Ok(Vec::new()),
        }
    }

    /// Reads the text, or the list when `list` is set. `pieces` are those
    /// [`compile`](Self::compile) gives.
    // Read on the path of every rule; see #331.
    #[inline(always)]
    pub(crate) fn read<'a, 'r, R: Recorder<'a>>(
        &'a self,
        pieces: &'a [TemplatePiece],
        fields: Fields<'r, 'a>,
        list: bool,
        recorder: &mut R,
    ) -> Option<Got<'a, 'r>> {
        match self {
            Self::Field(name) => read_field(name, fields, list, recorder),
            Self::Coalesce(names) => names
                .iter()
                .find_map(|name| read_field(name, fields, list, recorder)),
            Self::Const(value) => {
                recorder.constant(value);
                Some(Got::Read(Read::Text(Cow::Borrowed(value.as_str()))))
            }
            Self::Template(template) => {
                let mut text = String::new();
                for piece in pieces {
                    match piece {
                        TemplatePiece::Text(piece) => text.push_str(piece),
                        TemplatePiece::Field(name) => {
                            let value = fields.text(name);
                            recorder.read(name, value);
                            text.push_str(value?);
                        }
                        _ => return None,
                    }
                }
                let text = Cow::Owned(text);
                recorder.template(template, &text);
                Some(Got::Read(Read::Text(text)))
            }
        }
    }
}

/// The fields a rule reads: those the classifiers give, and those of the
/// record (#320). With a memo, the expressions that read them share results,
/// and with kept texts, the sources that start with the same ops (#376).
#[derive(Clone, Copy)]
pub(crate) struct Fields<'r, 'a> {
    record: &'r FieldRecord<'a>,
    more: Option<&'r More<'a>>,
}

/// What only some specs have for a record. Rules take [`Fields`] by value, so
/// both are behind one reference.
pub(crate) struct More<'a> {
    pub(crate) classified: Option<FieldRecord<'a>>,
    pub(crate) memo: Option<Memo<'a>>,
    pub(crate) kept: Option<Kept<'a>>,
}

impl<'r, 'a> Fields<'r, 'a> {
    pub(crate) fn new(record: &'r FieldRecord<'a>) -> Self {
        Self { record, more: None }
    }

    pub(crate) fn with(record: &'r FieldRecord<'a>, more: &'r More<'a>) -> Self {
        Self {
            record,
            more: Some(more),
        }
    }

    pub(crate) fn memo(self) -> Option<&'r Memo<'a>> {
        self.more.and_then(|more| more.memo.as_ref())
    }

    pub(crate) fn kept(self) -> Option<&'r Kept<'a>> {
        self.more.and_then(|more| more.kept.as_ref())
    }

    #[inline]
    pub(crate) fn text(self, name: &str) -> Option<&'r Cow<'a, str>> {
        self.more
            .and_then(|more| more.classified.as_ref()?.get_cow(name))
            .or_else(|| self.record.get_cow(name))
    }

    pub(crate) fn list(self, name: &str) -> Option<&'r [Cow<'a, str>]> {
        self.record.get_list(name)
    }
}

pub(crate) enum Read<'a> {
    Text(Cow<'a, str>),
    Items(Vec<Cow<'a, str>>),
}

// An owned record value is borrowed for the rule and only the result copied; see #235.
pub(crate) enum Got<'a, 'r> {
    Read(Read<'a>),
    Detached(&'r str),
}

#[inline]
pub(crate) fn read_field<'a, 'r, R: Recorder<'a>>(
    name: &'a str,
    fields: Fields<'r, 'a>,
    list: bool,
    recorder: &mut R,
) -> Option<Got<'a, 'r>> {
    if list && let Some(items) = fields.list(name) {
        recorder.items(name);
        return Some(Got::Read(Read::Items(items.to_vec())));
    }
    let text = fields.text(name);
    if !R::RECORDS
        && let Some(Cow::Owned(text)) = text
    {
        return Some(Got::Detached(text));
    }
    let text = text.cloned();
    recorder.read(name, text.as_ref());
    text.map(|text| Got::Read(Read::Text(text)))
}
