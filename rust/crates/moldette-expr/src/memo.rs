use std::cell::OnceCell;

use moldette_core::Value;

/// Why an expression gives no value.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Missing {
    /// A field it needs is not in the record.
    Absent,
    /// The function or operator of this name failed, or `type` for a
    /// conversion.
    Failed(&'static str),
}

/// The results of the parts that [`share_parts`](crate::share_parts) found, for one record. Each
/// is computed when an expression first needs it.
#[derive(Debug)]
pub struct Memo<'a>(Vec<OnceCell<Result<Value<'a>, Missing>>>);

impl<'a> Memo<'a> {
    /// For the number of parts that [`share_parts`](crate::share_parts) gave.
    pub fn new(parts: usize) -> Self {
        Self(vec![OnceCell::new(); parts])
    }

    pub(crate) fn part(&self, index: usize) -> Option<&OnceCell<Result<Value<'a>, Missing>>> {
        self.0.get(index)
    }
}
