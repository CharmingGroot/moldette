//! The expression language of moldette (#341): one text that gives one value
//! for a record, such as `round(float(price) * float(quantity), 2)`.
//!
//! An expression is checked when it is built: its syntax, its limits, and the
//! types its operators and functions take. The functions on texts and the
//! conversions come from the caller, through [`Library`] and [`Environment`].
//!
//! `moldette-mapper` runs the expressions of a configuration. Use this crate
//! through it; expressions are experimental, and this interface may change in
//! any minor version.

mod checker;
mod expression;
mod lexer;
mod library;
mod memo;
mod node;
mod number;
mod parser;
mod reads;
mod sharing;

pub use expression::{Environment, Expression, value_text};
pub use library::{Library, TextFunction};
pub use memo::{Memo, Missing};
pub use reads::{ExpressionReads, TimestampFormats};
pub use sharing::share_parts;

#[cfg(test)]
mod tests {
    use super::*;

    fn assert_send_sync<T: Send + Sync>() {}

    #[test]
    fn public_types_are_send_and_sync() {
        assert_send_sync::<Expression<()>>();
        assert_send_sync::<TextFunction>();
        assert_send_sync::<Missing>();
        assert_send_sync::<ExpressionReads>();
        assert_send_sync::<TimestampFormats>();
    }
}
