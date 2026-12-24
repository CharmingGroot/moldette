//! Maps rows that the caller's own CSV reader has already split, without the
//! parser layer: the mapper and resp layers read each row as a
//! [`FieldRecord`](moldette::FieldRecord) of named cells.
//!
//! The configuration is built once. Each input ties the source fields of the
//! rules to its own columns once, so two exports with their columns in another
//! order share one mapping. `binding.rs` holds the code that connects rows to
//! the library, and this file holds what the program decides about its files:
//! how header names compare, which columns an input must have, and what an
//! empty cell means.
//!
//! ```text
//! cargo run -p moldette-reader-rows-example
//! ```

mod binding;

use std::error::Error;
use std::process::ExitCode;

use binding::{Binding, Mapping};
use moldette_spec::json::JsonResponse;

const ORDERS: &str = include_str!("../../../../examples/reader-rows/orders.yaml");
const STORE: &str = include_str!("../../../../examples/reader-rows/store.csv");
const WEB: &str = include_str!("../../../../examples/reader-rows/web.csv");

/// The source fields every input must have a column for.
const REQUIRED: [&str; 1] = ["order id"];
/// The source fields an input may lack.
const OPTIONAL: [&str; 7] = [
    "customer id",
    "customer email",
    "phone",
    "mobile",
    "status",
    "quantity",
    "placed at",
];

/// Header names and the source names of the rules compare without surrounding
/// whitespace and case.
fn normalize(name: &str) -> String {
    name.trim().to_lowercase()
}

/// An empty cell is a field without a value, so `coalesce` and `fallback` go
/// on to the next source.
fn present(cell: &str) -> bool {
    !cell.is_empty()
}

/// Fails when a list above names a field the rules do not read, or leaves one
/// out: a name misspelled in either place is found before any input.
fn check_columns(mapping: &Mapping) -> Result<(), String> {
    let listed = || REQUIRED.iter().chain(&OPTIONAL);
    if let Some(name) = listed().find(|name| !mapping.reads().iter().any(|read| read == *name)) {
        return Err(format!("no rule reads `{name}`"));
    }
    match mapping
        .reads()
        .iter()
        .find(|read| !listed().any(|name| name == *read))
    {
        Some(read) => Err(format!("`{read}` is neither required nor optional")),
        None => Ok(()),
    }
}

/// Ties the mapping to the header of one input. A source field takes the one
/// column with its name: two such columns fail, as does a required field
/// without one. Other columns are not read.
fn bind<'m>(mapping: &'m Mapping, header: &[String]) -> Result<Binding<'m>, String> {
    let names: Vec<String> = header.iter().map(|name| normalize(name)).collect();
    let columns = |read: &str| {
        let read = normalize(read);
        names
            .iter()
            .enumerate()
            .filter(move |(_, name)| **name == read)
            .map(|(position, _)| position)
    };
    if let Some(read) = mapping
        .reads()
        .iter()
        .find(|read| columns(read).count() > 1)
    {
        return Err(format!("the header has two columns `{read}`"));
    }
    let binding = mapping.bind(|read| columns(read).next());
    match binding
        .missing()
        .iter()
        .find(|name| REQUIRED.contains(name))
    {
        Some(name) => Err(format!("the header has no column `{name}`")),
        None => Ok(binding),
    }
}

/// Stands for the CSV reader of the program: rows of cells, with quoted cells
/// that may hold commas, quotes and line breaks. It reports nothing: a quote
/// that is not closed and a row of another width are for a real reader to
/// find.
fn read_rows(text: &str) -> Vec<Vec<String>> {
    let (mut rows, mut row, mut cell) = (Vec::new(), Vec::new(), String::new());
    let (mut quoted, mut chars) = (false, text.chars().peekable());
    while let Some(c) = chars.next() {
        match c {
            '"' if quoted && chars.peek() == Some(&'"') => {
                chars.next();
                cell.push('"');
            }
            '"' if quoted || cell.is_empty() => quoted = !quoted,
            ',' if !quoted => row.push(std::mem::take(&mut cell)),
            '\n' if !quoted => {
                row.push(std::mem::take(&mut cell));
                rows.push(std::mem::take(&mut row));
            }
            '\r' if !quoted => {}
            _ => cell.push(c),
        }
    }
    if !cell.is_empty() || !row.is_empty() {
        row.push(cell);
        rows.push(row);
    }
    rows
}

/// The responses to the rows of one input, as JSON lines, and the optional
/// source fields it has no column for.
fn process(
    mapping: &Mapping,
    text: &str,
    present: fn(&str) -> bool,
) -> Result<(Vec<String>, Vec<String>), Box<dyn Error>> {
    let rows = read_rows(text);
    let Some((header, rows)) = rows.split_first() else {
        return Ok((Vec::new(), Vec::new()));
    };
    let binding = bind(mapping, header)?;
    let mut lines = Vec::with_capacity(rows.len());
    for (row, record) in rows.iter().zip(2..) {
        let response = binding.respond(row, present);
        lines.push(serde_json::to_string(
            &JsonResponse::new(&response).record(record),
        )?);
    }
    let missing = binding.missing().iter().map(|name| (*name).to_owned());
    Ok((lines, missing.collect()))
}

fn run() -> Result<(), Box<dyn Error>> {
    let mapping = Mapping::new(ORDERS)?;
    check_columns(&mapping)?;
    for (name, text) in [("store.csv", STORE), ("web.csv", WEB)] {
        let (lines, missing) =
            process(&mapping, text, present).map_err(|err| format!("{name}: {err}"))?;
        for column in missing {
            eprintln!("{name}: no column `{column}`");
        }
        for line in lines {
            println!("{line}");
        }
    }
    Ok(())
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("error: {err}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const EXPECTED: &str = include_str!("../../../../examples/reader-rows/expected.ndjson");

    fn mapping() -> Mapping {
        let mapping = Mapping::new(ORDERS).expect("valid configuration");
        check_columns(&mapping).expect("the lists name what the rules read");
        mapping
    }

    fn lines(mapping: &Mapping, text: &str) -> Vec<String> {
        process(mapping, text, present).expect("the header fits").0
    }

    fn error(result: Result<(Vec<String>, Vec<String>), Box<dyn Error>>) -> String {
        result.expect_err("the input fails").to_string()
    }

    #[test]
    fn responds_as_the_expected_output_shows() {
        let mapping = mapping();
        let actual = [lines(&mapping, STORE), lines(&mapping, WEB)].concat();
        assert_eq!(actual, EXPECTED.lines().collect::<Vec<_>>());
    }

    #[test]
    fn inputs_with_columns_in_another_order_share_one_mapping() {
        let mapping = mapping();
        let rows = read_rows(STORE);
        let width = rows[0].len();
        let moved: String = rows
            .iter()
            .map(|row| {
                let mut cells: Vec<String> = (0..width)
                    .map(|column| row.get(column).map_or("", String::as_str))
                    .map(|cell| format!("\"{}\"", cell.replace('"', "\"\"")))
                    .collect();
                cells.reverse();
                cells.insert(0, "extra".to_owned());
                cells.join(",") + "\n"
            })
            .collect();
        assert_eq!(lines(&mapping, &moved), lines(&mapping, STORE));
    }

    #[test]
    fn a_required_column_must_be_in_the_header() {
        let mapping = mapping();
        let renamed = STORE.replace("Order ID", "Order No");
        assert_eq!(
            error(process(&mapping, &renamed, present)),
            "the header has no column `order id`"
        );
    }

    #[test]
    fn an_optional_column_may_be_missing() {
        let (lines, missing) = process(&mapping(), WEB, present).expect("the header fits");
        assert_eq!(missing, ["phone", "status"]);
        assert_eq!(lines.len(), 2);
    }

    #[test]
    fn a_source_field_with_two_columns_fails() {
        let mapping = mapping();
        let twice = STORE.replace("Note", "phone");
        assert_eq!(
            error(process(&mapping, &twice, present)),
            "the header has two columns `phone`"
        );
        let unread = STORE.replace("Note", "Note,Note,");
        assert!(process(&mapping, &unread, present).is_ok());
    }

    #[test]
    fn a_rule_may_name_its_source_in_another_case() {
        let renamed = ORDERS.replace("from: quantity", "from: Quantity");
        let mapping = Mapping::new(&renamed).expect("valid configuration");
        let actual = process(&mapping, STORE, present).expect("the header fits");
        assert_eq!(actual.0, lines(&self::mapping(), STORE));
    }

    #[test]
    fn a_row_with_fewer_cells_fills_the_columns_from_the_left() {
        let mapping = mapping();
        let header = "Order ID,Phone,Status\n";
        let short = process(&mapping, &format!("{header}A-1\n"), present);
        assert_eq!(
            short.expect("the header fits").0,
            [r#"{"status":"missing_required","fields":["customer"],"emptied":[],"record":2}"#]
        );
        let header = "Order ID,Customer ID,Phone,Status\n";
        let whole = process(&mapping, &format!("{header}A-1,C-1,,Shipped\n"), present);
        let without_a_delimiter = process(&mapping, &format!("{header}A-1,C-1,Shipped\n"), present);
        assert_eq!(
            whole.expect("the header fits").0,
            [
                r#"{"status":"ok","fields":{"id":"A-1","customer":"C-1","status":"sent","reference":"A-1/C-1"},"emptied":[]}"#
            ]
        );
        assert_eq!(
            without_a_delimiter.expect("the header fits").0,
            [
                r#"{"status":"ok","fields":{"id":"A-1","customer":"C-1","contact":"Shipped","status":"open","reference":"A-1/C-1"},"emptied":[]}"#
            ]
        );
    }

    #[test]
    fn a_misspelled_source_field_is_found_before_any_input() {
        let rule = Mapping::new(&ORDERS.replace("from: quantity", "from: quantty"))
            .expect("the configuration builds");
        assert_eq!(
            check_columns(&rule),
            Err("no rule reads `quantity`".to_owned())
        );
        let unlisted = Mapping::new(&ORDERS.replace(
            "coalesce: [phone, mobile]",
            "coalesce: [phone, mobile, fax]",
        ))
        .expect("the configuration builds");
        assert_eq!(
            check_columns(&unlisted),
            Err("`fax` is neither required nor optional".to_owned())
        );
    }

    #[test]
    fn a_configuration_error_is_found_before_any_input() {
        assert!(Mapping::new(&ORDERS.replace("- lowercase", "- lower")).is_err());
        assert!(Mapping::new(&ORDERS.replace("target: quantity", "target: amount")).is_err());
        let without_resp = ORDERS.split("\nresp:").next().expect("mapper section");
        assert!(Mapping::new(without_resp).is_err());
    }

    #[test]
    fn a_kept_empty_cell_is_a_value_for_coalesce_and_fallback() {
        let mapping = mapping();
        let row =
            "Order ID,Customer ID,Customer Email,Phone,Mobile\nA-2,,bo@example.com,,555-0142\n";
        let absent = process(&mapping, row, present).expect("the header fits").0;
        let kept = process(&mapping, row, |_| true).expect("the header fits").0;
        assert_eq!(
            absent,
            [
                r#"{"status":"ok","fields":{"id":"A-2","customer":"bo@example.com","contact":"555-0142","status":"open"},"emptied":[]}"#
            ]
        );
        assert_eq!(
            kept,
            [
                r#"{"status":"ok","fields":{"id":"A-2","customer":"","contact":"","status":"open","reference":"A-2/"},"emptied":[]}"#
            ]
        );
        let op = ORDERS.replace(
            "coalesce: [phone, mobile], via: [trim]",
            "coalesce: [phone, mobile], via: [trim, empty_as_none]",
        );
        let op = Mapping::new(&op).expect("valid configuration");
        assert_eq!(
            process(&op, row, |_| true).expect("the header fits").0,
            [
                r#"{"status":"ok","fields":{"id":"A-2","customer":"","status":"open","reference":"A-2/"},"emptied":["contact"],"emptied_by":{"contact":"empty_as_none"}}"#
            ]
        );
    }
}
