//! Writes the results of the reference implementation that other
//! implementations are tested against, into `specification/reference-cases`:
//!
//! cargo run -p moldette-reference-cases -- regex > ../specification/reference-cases/regex.tsv
//! cargo run -p moldette-reference-cases -- backtrack > ../specification/reference-cases/backtrack.tsv
//! cargo run -p moldette-reference-cases -- mapper > ../specification/reference-cases/mapper.tsv
//! cargo run -p moldette-reference-cases -- expression > ../specification/reference-cases/expression.tsv
//! cargo run -p moldette-reference-cases -- timestamp > ../specification/reference-cases/timestamp.tsv
//! cargo run -p moldette-reference-cases -- parser > ../specification/reference-cases/parser.tsv
//! cargo run -p moldette-reference-cases -- spec > ../specification/reference-cases/spec.tsv
//! cargo run -p moldette-reference-cases -- config > ../specification/reference-cases/config.tsv
//! cargo run -p moldette-reference-cases -- framing > ../specification/reference-cases/framing.tsv
//! cargo run -p moldette-reference-cases -- encoding <encoding_rs source> ../specification/reference-cases/encoding

mod backtrack;
mod config;
mod encoding;
mod expression;
mod framing;
mod mapper;
mod parser;
mod regex;
mod spec;
mod timestamp;

fn main() {
    let args: Vec<String> = std::env::args().collect();
    match args.get(1).map(String::as_str) {
        Some("regex") => regex::write(),
        Some("backtrack") => backtrack::write(),
        Some("mapper") => mapper::write(),
        Some("expression") => expression::write(),
        Some("timestamp") => timestamp::write(),
        Some("parser") => parser::write(),
        Some("spec") => spec::write(),
        Some("config") => config::write(),
        Some("framing") => framing::write(),
        Some("encoding") if args.len() == 4 => encoding::write(
            std::path::Path::new(&args[2]),
            std::path::Path::new(&args[3]),
        ),
        _ => {
            eprintln!(
                "usage: moldette-reference-cases <regex|backtrack|mapper|expression|timestamp|parser|spec|config|framing|encoding>"
            );
            std::process::exit(2);
        }
    }
}

fn json(text: &str) -> String {
    serde_json::to_string(text).expect("text as JSON")
}
