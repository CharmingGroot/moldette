//! Contract types shared by the moldette layers.
//!
//! Every layer takes and returns only the types defined here, so that each
//! layer can be used without the others (#3).
//!
//! A value is absent when it is `None`. A missing field and a null are both
//! absent; an empty string is a value. Ops that cannot handle their input and
//! failed type conversions also yield `None` (#5, #13).
//!
//! The items hidden from this documentation are helpers of the other moldette
//! crates and can change in any release (#353).

mod backtrack;
mod context;
mod error;
mod explain;
mod mapped;
mod names;
mod pattern;
mod record;
mod required;
mod response;
mod schema;
mod template;
mod timestamp;
mod value;

#[doc(hidden)]
pub use backtrack::{BacktrackRegex, Spans, StepLimitError};
pub use context::Context;
pub use error::{ExpressionError, ExpressionErrorKind, SpecError};
pub use explain::{
    Explain, ExplainClassifier, ExplainCondition, ExplainField, ExplainRead, ExplainSource,
    ExplainStep,
};
pub use mapped::{EmptiedField, Mapped};
#[doc(hidden)]
pub use names::validate_field_names;
pub use pattern::{PatternErrorKind, RegexLimits};
#[doc(hidden)]
pub use pattern::{can_match_empty, check_pattern, matches_every_text};
pub use record::FieldRecord;
#[doc(hidden)]
pub use required::{fold_letters, required_texts};
pub use response::{Malformed, MissingRequired, Response, StatusCounts};
pub use schema::{Field, OutputSchema, OutputSchemaBuilder, Type};
#[doc(hidden)]
pub use template::{TemplatePiece, parse_template, template_fields};
pub use timestamp::Timestamp;
pub use value::Value;

#[cfg(test)]
mod tests {
    use super::*;

    fn assert_send_sync<T: Send + Sync>() {}

    #[test]
    fn public_types_are_send_and_sync() {
        assert_send_sync::<Context>();
        assert_send_sync::<TemplatePiece>();
        assert_send_sync::<Value<'_>>();
        assert_send_sync::<FieldRecord<'_>>();
        assert_send_sync::<Mapped<'_>>();
        assert_send_sync::<MissingRequired<'_>>();
        assert_send_sync::<Response<'_>>();
        assert_send_sync::<StatusCounts>();
        assert_send_sync::<OutputSchema>();
        assert_send_sync::<SpecError>();
        assert_send_sync::<ExpressionError>();
        assert_send_sync::<PatternErrorKind>();
        assert_send_sync::<RegexLimits>();
        assert_send_sync::<BacktrackRegex>();
        assert_send_sync::<Explain<'_>>();
        assert_send_sync::<ExplainField<'_>>();
        assert_send_sync::<ExplainClassifier<'_>>();
        assert_send_sync::<ExplainCondition<'_>>();
        assert_send_sync::<ExplainRead<'_>>();
        assert_send_sync::<ExplainSource<'_>>();
        assert_send_sync::<ExplainStep<'_>>();
    }
}
