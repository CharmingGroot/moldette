//! Maps raw records in JSON, CSV, `key=value` pairs or log lines to records of
//! a schema you declare, with the rules in one YAML or JSON configuration.
//!
//! - The parser reads fields from each record, the mapper cleans them up and
//!   converts them with ops such as `trim`, `split`, `replace`, `lookup`,
//!   `classify` and `timestamp`, and resp checks the result against the
//!   schema.
//! - Each record gets one [`Response`]: `Ok`, which lists the fields whose
//!   text gave no value and the op or conversion that failed,
//!   `MissingRequired`, `Malformed`, or `Emptied` when strict mode rejects
//!   such fields. A bad record does not stop the others.
//! - A configuration is checked when it is built. An unknown field, a wrong op
//!   or a required field with no source is an error before any record is
//!   read.
//! - Rules are configuration keys, and `expr` calculates a value from several
//!   fields, as in `float(price) * int(quantity)`. Expressions are
//!   experimental and not yet in the Kotlin library (#341). A program can
//!   register its own ops and input formats in the `Registry` of the `config`
//!   module.
//! - The same configuration gives the same responses in this crate, in the
//!   `moldette` command, in the `moldette-sidecar` HTTP server and in the
//!   Kotlin library on the JVM. The library does no I/O and builds for
//!   `wasm32-unknown-unknown`.
//!
//! `Pipeline` runs the parser, mapper and resp layers in turn (#2).
//!
//! Each layer crate is behind the feature of the same name and re-exported as
//! the module `parser`, `mapper`, `resp` or `config`. The `config` feature is
//! on by default and turns on the three other layers. `Pipeline` needs the
//! `parser`, `mapper` and `resp` features. The contract types of
//! `moldette-core` are re-exported at the root.
//!
//! The `framing` feature adds [`framing`], which splits an input stream
//! into raw records before the parser (#103).
//!
//! The `time-zone` feature turns on the `mapper` feature and the `time-zone`
//! feature of the mapper, which reads the `time_zone` argument of the
//! `timestamp` op with a bundled time zone database (#208).
//!
//! The `tracing` feature turns on the `tracing` feature of each layer
//! selected. The pipeline emits no signals of its own: in a batch, the parser
//! and mapper spans of each record are children of the
//! `moldette.resp.respond_batch` span (#7).
//!
//! # Threads and allocators
//!
//! A shared [`Pipeline`] scales with threads when each thread passes its
//! records to [`Pipeline::process_iter`] or [`Pipeline::process_batch`],
//! which reuse their parse and map buffers from one record to the next.
//! [`Pipeline::process`] allocates them again for every record (#223).
//!
//! Each record still allocates its [`Response`]. The default allocator of
//! musl serializes allocations across threads, so a program built for a
//! musl target can process records more slowly on eight threads than on one
//! (#222). Such a program should set a global allocator, as the `moldette`
//! command and the sidecar do with `mimalloc` (#224):
//!
//! ```ignore
//! #[global_allocator]
//! static ALLOCATOR: mimalloc::MiMalloc = mimalloc::MiMalloc;
//! ```
//!
//! ```
//! # #[cfg(feature = "config")]
//! # fn main() -> Result<(), Box<dyn std::error::Error>> {
//! use moldette::config::{Config, Registry};
//! use moldette::{Pipeline, Response};
//!
//! let yaml = r#"
//! schemas:
//!   - name: order
//!     version: 1
//!     fields:
//!       - {name: id, type: string, required: true}
//!       - {name: total, type: float}
//! parser:
//!   format: json
//!   fields: {id: /id, total: /total}
//! mapper:
//!   schema: {name: order, version: 1}
//! resp:
//!   schema: {name: order, version: 1}
//! "#;
//! let specs = Config::from_yaml(yaml)?.build(&Registry::new())?;
//! let pipeline = Pipeline::from_specs(&specs)?;
//! let response = pipeline.process(r#"{"id": "A-1", "total": 25.5}"#);
//! assert!(matches!(response, Response::Ok(_)));
//! # Ok(())
//! # }
//! # #[cfg(not(feature = "config"))]
//! # fn main() {}
//! ```

#[cfg(feature = "framing")]
pub mod framing;
#[cfg(all(feature = "parser", feature = "mapper", feature = "resp"))]
mod pipeline;

#[cfg(feature = "config")]
pub use moldette_config as config;
pub use moldette_core::{
    Context, EmptiedField, Explain, ExplainClassifier, ExplainCondition, ExplainField, ExplainRead,
    ExplainSource, ExplainStep, ExpressionError, ExpressionErrorKind, Field, FieldRecord,
    Malformed, Mapped, MissingRequired, OutputSchema, OutputSchemaBuilder, PatternErrorKind,
    RegexLimits, Response, SpecError, StatusCounts, Timestamp, Type, Value,
};
#[cfg(feature = "mapper")]
pub use moldette_mapper as mapper;
#[cfg(feature = "parser")]
pub use moldette_parser as parser;
#[cfg(feature = "resp")]
pub use moldette_resp as resp;
#[cfg(feature = "config")]
pub use pipeline::MissingSectionError;
#[cfg(all(feature = "parser", feature = "mapper", feature = "resp"))]
pub use pipeline::Pipeline;
