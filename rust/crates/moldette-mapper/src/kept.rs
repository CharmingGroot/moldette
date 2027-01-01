use std::borrow::Cow;
use std::cell::OnceCell;

use moldette_core::Context;

use crate::op::{CompiledOp, MapScratch};
use crate::ops::apply_ops;
use crate::recorder::Discard;

/// A place among the ops of a source where the text is kept for a record,
/// for the sources that start with the same ops (#376).
#[derive(Debug, Clone, Copy)]
pub(crate) struct Point {
    /// How many ops run before it.
    pub(crate) after: usize,
    slot: usize,
}

impl Point {
    pub(crate) fn new(after: usize, slot: usize) -> Self {
        Self { after, slot }
    }
}

/// The texts kept for one record. Each is computed by the first source that
/// needs it, and is the op that gave none when one did.
pub(crate) struct Kept<'a>(Vec<OnceCell<Result<Cow<'a, str>, &'a CompiledOp>>>);

impl<'a> Kept<'a> {
    /// For the number of texts that [`share_ops`](crate::shared::share_ops) gave.
    pub(crate) fn new(texts: usize) -> Self {
        Self(vec![OnceCell::new(); texts])
    }

    fn known<'r>(&'r self, point: &Point) -> Option<Shared<'a, 'r>> {
        self.0.get(point.slot)?.get().map(Text::of)
    }

    fn keep<'r>(
        &'r self,
        point: &Point,
        computed: Result<Cow<'a, str>, &'a CompiledOp>,
    ) -> Shared<'a, 'r> {
        match self.0.get(point.slot) {
            Some(cell) => Text::of(cell.get_or_init(|| computed)),
            None => computed.map(Text::Whole),
        }
    }
}

type Shared<'a, 'r> = Result<Text<'a, 'r>, &'a CompiledOp>;

/// A text that a value may borrow for as long as the record, or one that a
/// value is copied from.
pub(crate) enum Text<'a, 'r> {
    Whole(Cow<'a, str>),
    Detached(&'r str),
}

impl<'a, 'r> Text<'a, 'r> {
    fn of(kept: &'r Result<Cow<'a, str>, &'a CompiledOp>) -> Shared<'a, 'r> {
        match kept {
            Ok(Cow::Borrowed(text)) => Ok(Self::Whole(Cow::Borrowed(text))),
            Ok(Cow::Owned(text)) => Ok(Self::Detached(text)),
            Err(op) => Err(op),
        }
    }

    /// The text of a field of the record.
    pub(crate) fn field(text: &'r Cow<'a, str>) -> Self {
        match text {
            Cow::Borrowed(text) => Self::Whole(Cow::Borrowed(text)),
            Cow::Owned(text) => Self::Detached(text),
        }
    }

    fn into_cow(self) -> Cow<'r, str>
    where
        'a: 'r,
    {
        match self {
            Self::Whole(text) => text,
            Self::Detached(text) => Cow::Borrowed(text),
        }
    }
}

/// The text after the ops of `via` up to the last of `points`, or the op that
/// gives none. Only the ops after the last point whose text is kept run, and
/// the texts of the points after it are kept.
pub(crate) fn leading<'a: 'r, 'r>(
    points: &[Point],
    via: &'a [CompiledOp],
    text: Text<'a, 'r>,
    kept: &'r Kept<'a>,
    context: &Context,
    scratch: &mut MapScratch,
) -> Shared<'a, 'r> {
    let mut text = text;
    let mut after = 0;
    let mut passed = 0;
    for (index, point) in points.iter().enumerate().rev() {
        if let Some(known) = kept.known(point) {
            text = known?;
            after = point.after;
            passed = index + 1;
            break;
        }
    }
    for point in points.iter().skip(passed) {
        let ops = via.get(after..point.after).unwrap_or_default();
        let computed = match text {
            Text::Whole(text) => apply_ops(ops, text, context, &mut Discard, scratch),
            Text::Detached(text) => {
                apply_ops(ops, Cow::Borrowed(text), context, &mut Discard, scratch)
                    .map(|text| Cow::Owned(text.into_owned()))
            }
        };
        text = kept.keep(point, computed)?;
        after = point.after;
    }
    Ok(text)
}

/// The text after all the ops of `via`, of which those up to the last of
/// `points` are shared, or the op that gives none.
pub(crate) fn apply_shared<'a: 'r, 'r>(
    points: &[Point],
    via: &'a [CompiledOp],
    text: Text<'a, 'r>,
    kept: &'r Kept<'a>,
    context: &Context,
    scratch: &mut MapScratch,
) -> Result<Cow<'r, str>, &'a CompiledOp> {
    let text = leading(points, via, text, kept, context, scratch)?;
    let after = points.last().map_or(0, |point| point.after);
    let rest = via.get(after..).unwrap_or_default();
    apply_ops(rest, text.into_cow(), context, &mut Discard, scratch)
}
