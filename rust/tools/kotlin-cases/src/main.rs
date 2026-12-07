//! Writes the results of the Rust implementation that the Kotlin modules are
//! tested against:
//!
//! cargo run -p moldette-kotlin-cases -- regex > ../kotlin/regex/src/test/resources/rust-regex-cases.tsv
//! cargo run -p moldette-kotlin-cases -- mapper > ../kotlin/mapper/src/test/resources/rust-mapper-cases.tsv
//! cargo run -p moldette-kotlin-cases -- timestamp > ../kotlin/mapper/src/test/resources/rust-timestamp-cases.tsv
//! cargo run -p moldette-kotlin-cases -- parser > ../kotlin/parser/src/test/resources/rust-parser-cases.tsv
//! cargo run -p moldette-kotlin-cases -- spec > ../kotlin/spec/src/test/resources/rust-spec-cases.tsv
//! cargo run -p moldette-kotlin-cases -- config > ../kotlin/config/src/test/resources/rust-config-cases.tsv
//! cargo run -p moldette-kotlin-cases -- framing > ../kotlin/moldette/src/test/resources/rust-framing-cases.tsv

mod config;
mod framing;
mod mapper;
mod parser;
mod regex;
mod spec;
mod timestamp;

fn main() {
    match std::env::args().nth(1).as_deref() {
        Some("regex") => regex::write(),
        Some("mapper") => mapper::write(),
        Some("timestamp") => timestamp::write(),
        Some("parser") => parser::write(),
        Some("spec") => spec::write(),
        Some("config") => config::write(),
        Some("framing") => framing::write(),
        _ => {
            eprintln!(
                "usage: moldette-kotlin-cases <regex|mapper|timestamp|parser|spec|config|framing>"
            );
            std::process::exit(2);
        }
    }
}

fn json(text: &str) -> String {
    serde_json::to_string(text).expect("text as JSON")
}
