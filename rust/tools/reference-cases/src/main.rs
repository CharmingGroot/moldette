//! Writes the results of the reference implementation that other
//! implementations are tested against, into `specification/reference-cases`:
//!
//! cargo run -p moldette-reference-cases -- regex > ../specification/reference-cases/regex.tsv
//! cargo run -p moldette-reference-cases -- mapper > ../specification/reference-cases/mapper.tsv
//! cargo run -p moldette-reference-cases -- timestamp > ../specification/reference-cases/timestamp.tsv
//! cargo run -p moldette-reference-cases -- parser > ../specification/reference-cases/parser.tsv
//! cargo run -p moldette-reference-cases -- spec > ../specification/reference-cases/spec.tsv
//! cargo run -p moldette-reference-cases -- config > ../specification/reference-cases/config.tsv
//! cargo run -p moldette-reference-cases -- framing > ../specification/reference-cases/framing.tsv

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
                "usage: moldette-reference-cases <regex|mapper|timestamp|parser|spec|config|framing>"
            );
            std::process::exit(2);
        }
    }
}

fn json(text: &str) -> String {
    serde_json::to_string(text).expect("text as JSON")
}
