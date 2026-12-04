//! Writes the results of the Rust implementation that the Kotlin modules are
//! tested against:
//!
//! cargo run -p moldette-kotlin-cases -- regex > ../kotlin/regex/src/test/resources/rust-regex-cases.tsv
//! cargo run -p moldette-kotlin-cases -- mapper > ../kotlin/mapper/src/test/resources/rust-mapper-cases.tsv

mod mapper;
mod regex;

fn main() {
    match std::env::args().nth(1).as_deref() {
        Some("regex") => regex::write(),
        Some("mapper") => mapper::write(),
        _ => {
            eprintln!("usage: moldette-kotlin-cases <regex|mapper>");
            std::process::exit(2);
        }
    }
}

fn json(text: &str) -> String {
    serde_json::to_string(text).expect("text as JSON")
}
