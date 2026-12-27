use std::fmt;

use crate::cursor::{Cursor, MapReader};
use crate::error::{LoadError, LoadErrorKind};
use crate::node::{NodeValue, Scalar, reject_duplicate_keys, without_bom};
use crate::position::Position;
use crate::{json, yaml};

/// Example records and what a configuration is expected to give for each, a
/// file apart from the configuration (#326).
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct Examples {
    pub examples: Vec<ExampleEntry>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct ExampleEntry {
    pub name: Option<String>,
    /// The record without the line break that a YAML block scalar ends in.
    pub record: String,
    pub status: ExpectedStatus,
    /// The fields to compare; empty unless the status is `ok`.
    pub fields: Vec<(String, ExpectedValue)>,
    /// The position of the example in the text it was read from.
    pub position: Option<Position>,
}

/// The status of the response expected for a record.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExpectedStatus {
    Ok,
    Malformed,
    MissingRequired,
    Emptied,
}

impl fmt::Display for ExpectedStatus {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Ok => "ok",
            Self::Malformed => "malformed",
            Self::MissingRequired => "missing_required",
            Self::Emptied => "emptied",
        })
    }
}

/// The value expected of an output field, with a scalar as its text.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum ExpectedValue {
    /// `null`: the field has no value.
    Absent,
    Text(String),
    List(Vec<String>),
}

impl Examples {
    /// A byte order mark at the start of `text` is skipped.
    pub fn from_yaml(text: &str) -> Result<Self, LoadError> {
        Self::decode(Cursor::new(&yaml::read(without_bom(text))?, String::new()))
    }

    /// A byte order mark at the start of `text` is skipped.
    pub fn from_json(text: &str) -> Result<Self, LoadError> {
        Self::decode(Cursor::new(&json::read(without_bom(text))?, String::new()))
    }

    fn decode(root: Cursor<'_>) -> Result<Self, LoadError> {
        reject_duplicate_keys(root.node, "")?;
        Ok(Self {
            examples: root.list(example)?,
        })
    }
}

fn example(cursor: Cursor<'_>) -> Result<ExampleEntry, LoadError> {
    let position = cursor.node.position;
    let map = cursor.map()?;
    map.allow(&["name", "record", "status", "fields"])?;
    let record = map.require("record")?.string()?;
    Ok(ExampleEntry {
        name: map.get("name").map(|name| name.string()).transpose()?,
        record: record.strip_suffix('\n').unwrap_or(&record).to_owned(),
        status: status(&map)?,
        fields: match map.get("fields") {
            Some(fields) => fields
                .map()?
                .entries()
                .map(|(name, value)| Ok((name.to_owned(), expected_value(value)?)))
                .collect::<Result<_, _>>()?,
            None => Vec::new(),
        },
        position,
    })
}

fn status(map: &MapReader<'_>) -> Result<ExpectedStatus, LoadError> {
    let Some(cursor) = map.get("status") else {
        return Ok(ExpectedStatus::Ok);
    };
    let status = match cursor.string()?.as_str() {
        "ok" => return Ok(ExpectedStatus::Ok),
        "malformed" => ExpectedStatus::Malformed,
        "missing_required" => ExpectedStatus::MissingRequired,
        "emptied" => ExpectedStatus::Emptied,
        name => return Err(cursor.error(LoadErrorKind::UnknownStatus(name.to_owned()))),
    };
    match map.get("fields") {
        Some(_) => Err(cursor
            .error(LoadErrorKind::ConflictingKeys(
                "status".to_owned(),
                "fields".to_owned(),
            ))
            .with_hint("only a record with the status `ok` has values to compare")),
        None => Ok(status),
    }
}

fn expected_value(cursor: Cursor<'_>) -> Result<ExpectedValue, LoadError> {
    match &cursor.node.value {
        NodeValue::Scalar(Scalar::Null) => Ok(ExpectedValue::Absent),
        NodeValue::Sequence(_) => cursor.list(|item| item.text()).map(ExpectedValue::List),
        _ => cursor.text().map(ExpectedValue::Text),
    }
}
