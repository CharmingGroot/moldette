use crate::model::{ConditionEntry, FieldTestEntry, FormatEntry, ParserSection};
use crate::node::{index_path, key_path};
use crate::position::Position;

pub(crate) fn parser_field_names<'s>(
    section: &'s ParserSection,
    path: &str,
) -> Vec<(&'s str, String, Option<Position>)> {
    let fields_path = key_path(path, "fields");
    let mut names: Vec<_> = section
        .fields
        .iter()
        .enumerate()
        .map(|(i, (name, _))| {
            (
                name.as_str(),
                key_path(&fields_path, name),
                section.field_positions.get(i).copied().flatten(),
            )
        })
        .collect();
    for (i, body) in section.bodies.iter().enumerate() {
        names.extend(parser_field_names(&body.parser, &body_path(path, i)));
    }
    names
}

/// The tests of a condition at `path`, each with its own path.
pub(crate) fn condition_tests<'c>(
    entry: &'c ConditionEntry,
    path: &str,
) -> Vec<(String, &'c FieldTestEntry)> {
    let list = |key: &str, conditions: &'c [ConditionEntry]| {
        let list_path = key_path(path, key);
        conditions
            .iter()
            .enumerate()
            .flat_map(|(i, condition)| condition_tests(condition, &index_path(&list_path, i)))
            .collect()
    };
    match entry {
        ConditionEntry::Test(test) => vec![(path.to_owned(), test)],
        ConditionEntry::All(conditions) => list("all", conditions),
        ConditionEntry::Any(conditions) => list("any", conditions),
    }
}

pub(crate) fn body_path(path: &str, index: usize) -> String {
    index_path(&key_path(path, "bodies"), index)
}

pub(crate) fn list_field_names(section: &ParserSection) -> Vec<&str> {
    let mut names: Vec<&str> = match section.format {
        FormatEntry::Json => section
            .fields
            .iter()
            .filter(|(_, path)| path.split('/').skip(1).any(|token| token == "-"))
            .map(|(name, _)| name.as_str())
            .collect(),
        _ => Vec::new(),
    };
    for body in &section.bodies {
        names.extend(list_field_names(&body.parser));
    }
    names
}
