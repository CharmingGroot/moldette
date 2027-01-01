//! Maps a [`FieldRecord`](moldette_core::FieldRecord) onto an
//! [`OutputSchema`](moldette_core::OutputSchema).
//!
//! Each output field takes its value from a source field, passes it through
//! the ops of its rule and converts it to the field's schema type. A value
//! that an op or the conversion cannot handle is absent and reported as
//! emptied, with what failed (#5, #157). A rule with several [`Candidate`]s
//! takes the first that gives a value (#331). A [`Classifier`] gives several
//! source fields at once from one list of patterns (#320). An expression
//! computes a value or a condition from several source fields (#341).
//!
//! With the `tracing` feature, building a spec runs in an `INFO` span
//! `moldette.mapper.build` that reports a failure as a `DEBUG` event
//! `moldette.mapper.spec_error`. Each record is mapped in a `TRACE` span
//! `moldette.mapper.map` with a `TRACE` event `moldette.mapper.emptied` per
//! emptied field.
//! Signals carry schema and field names, never record values (#7).

mod case;
mod case_tables;
mod classifier;
mod classify;
mod coerce;
#[macro_use]
mod op_methods;
mod condition;
mod expression;
mod kept;
mod op;
mod ops;
mod recorder;
mod rule;
mod shared;
mod source;
mod spec;
mod telemetry;

pub use classifier::{Classifier, ClassifierRule};
pub use condition::{Comparison, Condition};
pub use op::{MapScratch, Op, TimestampDefaults, Unmatched};
#[doc(hidden)]
pub use op::{has_utc_name_without_offset, has_year_without_century};
pub use ops::Ops;
pub use rule::{Candidate, Rule};
pub use spec::{MapperSpec, MapperSpecBuilder};

#[cfg(test)]
mod tests {
    use std::panic::{RefUnwindSafe, UnwindSafe};

    use super::*;

    fn assert_send_sync<T: Send + Sync>() {}

    fn assert_unwind_safe<T: UnwindSafe + RefUnwindSafe>() {}

    #[test]
    fn public_types_are_send_and_sync() {
        assert_send_sync::<MapperSpec>();
        assert_send_sync::<MapperSpecBuilder>();
        assert_send_sync::<Rule>();
        assert_send_sync::<Candidate>();
        assert_send_sync::<Condition>();
        assert_send_sync::<Classifier>();
        assert_send_sync::<ClassifierRule>();
        assert_send_sync::<Comparison>();
        assert_send_sync::<Ops>();
        assert_send_sync::<TimestampDefaults>();
        assert_send_sync::<Unmatched>();
        assert_send_sync::<Box<dyn Op>>();
    }

    #[test]
    fn spec_stays_unwind_safe_with_custom_ops() {
        assert_unwind_safe::<MapperSpec>();
        assert_unwind_safe::<Rule>();
    }
}
