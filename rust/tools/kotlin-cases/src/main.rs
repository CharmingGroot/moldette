//! Writes the results of the Rust implementation that the Kotlin modules are
//! tested against:
//!
//! cargo run -p moldette-kotlin-cases -- regex > ../kotlin/regex/src/test/resources/rust-regex-cases.tsv
//! cargo run -p moldette-kotlin-cases -- mapper > ../kotlin/mapper/src/test/resources/rust-mapper-cases.tsv
//! cargo run -p moldette-kotlin-cases -- timestamp > ../kotlin/mapper/src/test/resources/rust-timestamp-cases.tsv

mod mapper;
mod regex;
mod timestamp;

fn main() {
    match std::env::args().nth(1).as_deref() {
        Some("regex") => regex::write(),
        Some("mapper") => mapper::write(),
        Some("timestamp") => timestamp::write(),
        _ => {
            eprintln!("usage: moldette-kotlin-cases <regex|mapper|timestamp>");
            std::process::exit(2);
        }
    }
}

fn json(text: &str) -> String {
    serde_json::to_string(text).expect("text as JSON")
}
