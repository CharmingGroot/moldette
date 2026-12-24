//! Reads a moldette configuration written in YAML or JSON into a
//! [`Config`] and builds the layer specs it describes.
//!
//! Both formats are read into one tree that keeps scalar text as written, so
//! `"01"` stays text. Unknown keys, duplicate keys, mutually exclusive keys
//! and YAML anchors, aliases and tags are rejected with the key path and, for
//! YAML, the line and column (#14). Nothing is read from files (#2).
//!
//! [`Config::build`] calls the parser, mapper and resp builders for the
//! sections present. Caller-defined ops and formats come from a [`Registry`]
//! passed to the call.
//!
//! [`Config::check`] reports what the sections get wrong together, such as a
//! rule reading a field the parser never outputs. Errors fail the build, and
//! warnings are kept in [`Specs::report`]. [`Specs::digest`] identifies the
//! configuration the specs were built from, and [`Specs::lineage`] traces each
//! output field back to the raw record.
//!
//! [`Examples`] reads records and the values expected for them, which a test
//! compares with the responses.

mod arguments;
mod check;
mod cursor;
mod diagnostic;
mod digest;
mod error;
mod examples;
mod fields;
mod json;
mod lineage;
mod lower;
mod model;
mod node;
mod position;
mod registry;
mod yaml;

pub use arguments::{Argument, Arguments};
pub use diagnostic::{Diagnostic, DiagnosticKind, Report, Severity};
pub use error::{LoadError, LoadErrorKind, ValueKind};
pub use examples::{ExampleEntry, Examples, ExpectedStatus, ExpectedValue};
pub use lineage::{
    Lineage, LineageCandidate, LineageClassifier, LineageCondition, LineageExpression,
    LineageField, LineagePath, LineageRead, LineageSource, LineageTest,
};
pub use lower::Specs;
pub use model::{
    BodyEntry, CandidateEntry, ClassifierEntry, ClassifierRuleEntry, ConditionEntry, Config,
    FieldEntry, FieldTestEntry, FormatEntry, LimitsSection, MapperSection, OpEntry, ParserSection,
    RespSection, RuleEntry, SchemaEntry, SchemaRef, SourceEntry, TestEntry,
};
pub use position::Position;
pub use registry::{Registry, RegistryError};

#[cfg(test)]
mod tests {
    use super::*;

    fn assert_send_sync<T: Send + Sync>() {}

    #[test]
    fn public_types_are_send_and_sync() {
        assert_send_sync::<Config>();
        assert_send_sync::<Examples>();
        assert_send_sync::<LoadError>();
        assert_send_sync::<Arguments>();
        assert_send_sync::<Argument<'static>>();
        assert_send_sync::<Registry>();
        assert_send_sync::<RegistryError>();
        assert_send_sync::<Specs>();
        assert_send_sync::<Report>();
        assert_send_sync::<Diagnostic>();
        assert_send_sync::<DiagnosticKind>();
        assert_send_sync::<Severity>();
        assert_send_sync::<Lineage>();
        assert_send_sync::<LineageField>();
        assert_send_sync::<LineageClassifier>();
        assert_send_sync::<LineageSource>();
        assert_send_sync::<LineageCandidate>();
        assert_send_sync::<LineageRead>();
        assert_send_sync::<LineagePath>();
    }
}
