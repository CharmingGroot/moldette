use std::collections::HashSet;
use std::fmt;
use std::sync::Arc;

use crate::error::{LoadError, LoadErrorKind};
use crate::position::Position;

#[derive(Debug, Clone, Eq)]
pub(crate) struct Node {
    pub(crate) value: NodeValue,
    pub(crate) position: Option<Position>,
}

impl PartialEq for Node {
    fn eq(&self, other: &Self) -> bool {
        self.value == other.value
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum NodeValue {
    Map(Vec<(Key, Node)>),
    Sequence(Vec<Node>),
    Scalar(Scalar),
}

#[derive(Debug, Clone, Eq)]
pub(crate) struct Key {
    pub(crate) text: String,
    pub(crate) position: Option<Position>,
}

impl PartialEq for Key {
    fn eq(&self, other: &Self) -> bool {
        self.text == other.text
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Scalar {
    Plain(String),
    Text(String),
    Number(String),
    Bool(bool),
    Null,
}

/// The nodes a [`Config`](crate::Config) was read from, kept to place the
/// errors of its build. Not part of its value, so two are always equal (#314).
#[derive(Clone)]
pub(crate) struct Source(Arc<Node>);

impl Source {
    pub(crate) fn new(root: Node) -> Self {
        Self(Arc::new(root))
    }

    pub(crate) fn root(&self) -> &Node {
        &self.0
    }
}

impl PartialEq for Source {
    fn eq(&self, _other: &Self) -> bool {
        true
    }
}

impl Eq for Source {}

impl fmt::Debug for Source {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Source")
    }
}

/// The position of the node whose key path, as [`key_path`] and
/// [`index_path`] write it, is `path`.
pub(crate) fn position_at(root: &Node, path: &str) -> Option<Position> {
    find(root, String::new(), path)?.position
}

fn find<'n>(node: &'n Node, at: String, path: &str) -> Option<&'n Node> {
    if at == path {
        return Some(node);
    }
    if !path.starts_with(&at) {
        return None;
    }
    match &node.value {
        NodeValue::Map(entries) => entries
            .iter()
            .find_map(|(key, value)| find(value, key_path(&at, &key.text), path)),
        NodeValue::Sequence(items) => items
            .iter()
            .enumerate()
            .find_map(|(i, item)| find(item, index_path(&at, i), path)),
        NodeValue::Scalar(_) => None,
    }
}

pub(crate) const MAX_DEPTH: usize = 128;

pub(crate) fn key_path(path: &str, key: &str) -> String {
    if path.is_empty() {
        key.to_owned()
    } else {
        format!("{path}.{key}")
    }
}

pub(crate) fn index_path(path: &str, index: usize) -> String {
    format!("{path}[{index}]")
}

pub(crate) fn reject_duplicate_keys(node: &Node, path: &str) -> Result<(), LoadError> {
    match &node.value {
        NodeValue::Map(entries) => {
            let mut seen = HashSet::new();
            for (key, value) in entries {
                if !seen.insert(key.text.as_str()) {
                    return Err(LoadError::new(
                        LoadErrorKind::DuplicateKey(key.text.clone()),
                        path.to_owned(),
                        key.position,
                    ));
                }
                reject_duplicate_keys(value, &key_path(path, &key.text))?;
            }
            Ok(())
        }
        NodeValue::Sequence(items) => items
            .iter()
            .enumerate()
            .try_for_each(|(i, item)| reject_duplicate_keys(item, &index_path(path, i))),
        NodeValue::Scalar(_) => Ok(()),
    }
}
