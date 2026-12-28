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

/// A part of a condition that reads fields.
#[derive(Clone, Copy)]
pub(crate) enum ConditionPart<'c> {
    Test(&'c FieldTestEntry),
    Expression(&'c str),
}

/// The tests and expressions of a condition at `path`, each with its own
/// path.
pub(crate) fn condition_parts<'c>(
    entry: &'c ConditionEntry,
    path: &str,
) -> Vec<(String, ConditionPart<'c>)> {
    let list = |key: &str, conditions: &'c [ConditionEntry]| {
        let list_path = key_path(path, key);
        conditions
            .iter()
            .enumerate()
            .flat_map(|(i, condition)| condition_parts(condition, &index_path(&list_path, i)))
            .collect()
    };
    match entry {
        ConditionEntry::Test(test) => vec![(path.to_owned(), ConditionPart::Test(test))],
        ConditionEntry::Expression(text) => {
            vec![(path.to_owned(), ConditionPart::Expression(text))]
        }
        ConditionEntry::All(conditions) => list("all", conditions),
        ConditionEntry::Any(conditions) => list("any", conditions),
    }
}

pub(crate) fn body_path(path: &str, index: usize) -> String {
    index_path(&key_path(path, "bodies"), index)
}

/// The fields of `delimited` sections in which an empty column is an empty
/// text.
pub(crate) fn empty_text_columns(section: &ParserSection) -> Vec<&str> {
    let mut names: Vec<&str> = match section.format {
        FormatEntry::Delimited { .. }
            if !section.empty_as_none && section.none_values.is_empty() =>
        {
            (section.fields.iter())
                .map(|(name, _)| name.as_str())
                .collect()
        }
        _ => Vec::new(),
    };
    for body in &section.bodies {
        names.extend(empty_text_columns(&body.parser));
    }
    names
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
