use std::borrow::Cow;
use std::fmt;

use moldette_core::{Malformed, SpecError};
use serde::de::{
    self, DeserializeSeed, Deserializer as _, IgnoredAny, MapAccess, SeqAccess, Visitor,
};
use serde_json::value::RawValue;

use crate::text::array_index;

#[derive(Debug, Clone)]
pub(crate) struct JsonPaths {
    root: Node,
    lists: Vec<bool>,
}

// Reads every element of an array; see #150.
const EVERY_ELEMENT: &str = "-";

#[derive(Debug, Clone, Default)]
struct Node {
    fields: Vec<usize>,
    children: Vec<Child>,
    list_fields: Vec<usize>,
}

#[derive(Debug, Clone)]
struct Child {
    token: String,
    index: Option<usize>,
    node: Node,
}

impl JsonPaths {
    pub(crate) fn new(pointers: &[String]) -> Result<Self, SpecError> {
        let mut root = Node::default();
        let mut lists = Vec::with_capacity(pointers.len());
        for (field, pointer) in pointers.iter().enumerate() {
            let tokens =
                reference_tokens(pointer).ok_or_else(|| SpecError::InvalidPath(pointer.clone()))?;
            let every = tokens.iter().filter(|t| *t == EVERY_ELEMENT).count();
            if every > 1 {
                return Err(SpecError::InvalidPath(pointer.clone()));
            }
            let mut node = &mut root;
            for token in tokens {
                let every_element = token == EVERY_ELEMENT;
                node = node.child_mut(token);
                if every_element {
                    node.list_fields.push(field);
                }
            }
            node.fields.push(field);
            lists.push(every == 1);
        }
        Ok(Self { root, lists })
    }

    pub(crate) fn lists(&self) -> &[bool] {
        &self.lists
    }

    pub(crate) fn find<'a>(
        &self,
        raw: &'a str,
        values: &mut [Option<Cow<'a, str>>],
        items: &mut [Option<Vec<Cow<'a, str>>>],
    ) -> Result<(), Malformed> {
        // Retried in two passes so that a scalar where a path expects an object is kept; see #236.
        self.walk(raw, values, items, true)
            .or_else(|_| {
                values.fill(None);
                items.fill(None);
                self.walk(raw, values, items, false)
            })
            .map_err(|err| unreadable(raw, err))?;
        let document = raw.trim_matches([' ', '\t', '\n', '\r']);
        for &field in &self.root.fields {
            if let Some(value) = values.get_mut(field) {
                *value = Some(Cow::Borrowed(document));
            }
        }
        for value in values.iter_mut() {
            *value = match value.take() {
                Some(Cow::Borrowed(text)) => field_value(text)?,
                other => other,
            };
        }
        for list in items.iter_mut().flatten() {
            let mut texts = Vec::with_capacity(list.len());
            for item in list.drain(..) {
                if let Cow::Borrowed(text) = item
                    && let Some(text) = field_value(text)?
                {
                    texts.push(text);
                }
            }
            *list = texts;
        }
        Ok(())
    }

    /// The pointers of the object members that no path names, in the order of
    /// the record, or none when `raw` is not a JSON object.
    pub(crate) fn unknown(&self, raw: &str) -> Vec<String> {
        let mut unknown = Vec::new();
        if !self.root.fields.is_empty() {
            return unknown;
        }
        let mut deserializer = serde_json::Deserializer::from_str(raw);
        let walked = deserializer
            .deserialize_map(Unknown {
                nodes: vec![&self.root],
                pointer: String::new(),
                unknown: &mut unknown,
            })
            .and_then(|()| deserializer.end());
        match walked {
            Ok(()) => unknown,
            Err(_) => Vec::new(),
        }
    }

    fn walk<'a>(
        &self,
        raw: &'a str,
        values: &mut [Option<Cow<'a, str>>],
        items: &mut [Option<Vec<Cow<'a, str>>>],
        one_pass: bool,
    ) -> Result<(), serde_json::Error> {
        let mut deserializer = serde_json::Deserializer::from_str(raw);
        deserializer.deserialize_map(Walk {
            node: &self.root,
            texts: values,
            items,
            listing: false,
            one_pass,
        })?;
        deserializer.end()
    }
}

fn field_value(text: &str) -> Result<Option<Cow<'_, str>>, Malformed> {
    match text.strip_prefix('"').and_then(|s| s.strip_suffix('"')) {
        Some(content) if !content.contains('\\') => Ok(Some(Cow::Borrowed(content))),
        Some(_) => serde_json::from_str::<String>(text)
            .map(|s| Some(Cow::Owned(s)))
            .map_err(malformed),
        None if text == "null" => Ok(None),
        None => Ok(Some(Cow::Borrowed(text))),
    }
}

fn reference_tokens(pointer: &str) -> Option<Vec<String>> {
    if pointer.is_empty() {
        return Some(Vec::new());
    }
    pointer
        .strip_prefix('/')?
        .split('/')
        .map(unescape)
        .collect()
}

fn unescape(token: &str) -> Option<String> {
    let mut unescaped = String::with_capacity(token.len());
    let mut chars = token.chars();
    while let Some(c) = chars.next() {
        match c {
            '~' => match chars.next()? {
                '0' => unescaped.push('~'),
                '1' => unescaped.push('/'),
                _ => return None,
            },
            _ => unescaped.push(c),
        }
    }
    Some(unescaped)
}

fn malformed(err: serde_json::Error) -> Malformed {
    Malformed::new(format!("invalid JSON: {err}"))
}

fn unreadable(raw: &str, err: serde_json::Error) -> Malformed {
    let found = match raw
        .trim_start_matches([' ', '\t', '\n', '\r'])
        .as_bytes()
        .first()
    {
        None => return Malformed::new("the record is empty"),
        Some(b'[') => "an array",
        Some(b'"') if err.is_data() => "a string",
        Some(b't' | b'f') if err.is_data() => "a bool",
        Some(b'n') if err.is_data() => "null",
        Some(b'-' | b'0'..=b'9') if err.is_data() => "a number",
        _ => return malformed(err),
    };
    Malformed::new(format!("expected a JSON object, found {found}"))
}

impl Node {
    fn child_mut(&mut self, token: String) -> &mut Node {
        let position = match self.children.iter().position(|c| c.token == token) {
            Some(position) => position,
            None => {
                self.children.push(Child {
                    index: array_index(&token),
                    token,
                    node: Node::default(),
                });
                self.children.len() - 1
            }
        };
        &mut self.children[position].node
    }

    fn element(&self, index: usize) -> Option<&Child> {
        self.children.iter().find(|c| c.index == Some(index))
    }

    fn is_descended(&self) -> bool {
        self.fields.is_empty() && !self.children.is_empty()
    }
}

struct Walk<'s, 'a> {
    node: &'s Node,
    texts: &'s mut [Option<Cow<'a, str>>],
    items: &'s mut [Option<Vec<Cow<'a, str>>>],
    listing: bool,
    one_pass: bool,
}

impl<'a> Walk<'_, 'a> {
    fn take<E: de::Error>(
        &mut self,
        node: &Node,
        value: &'a RawValue,
        listing: bool,
    ) -> Result<(), E> {
        let text = value.get();
        for &field in &node.fields {
            if listing {
                if let Some(items) = self.items.get_mut(field) {
                    items.get_or_insert_with(Vec::new).push(Cow::Borrowed(text));
                }
            } else if let Some(slot) = self.texts.get_mut(field) {
                slot.get_or_insert(Cow::Borrowed(text));
            }
        }
        if node.children.is_empty() {
            return Ok(());
        }
        let mut deserializer = serde_json::Deserializer::from_str(text);
        let walk = self.descend(node, listing);
        match text.as_bytes().first() {
            Some(b'{') => deserializer.deserialize_map(walk),
            Some(b'[') => deserializer.deserialize_seq(walk),
            _ => Ok(()),
        }
        .map_err(E::custom)
    }

    fn descend<'w>(&'w mut self, node: &'w Node, listing: bool) -> Walk<'w, 'a> {
        Walk {
            node,
            texts: self.texts,
            items: self.items,
            listing,
            one_pass: self.one_pass,
        }
    }
}

impl<'de> DeserializeSeed<'de> for Walk<'_, 'de> {
    type Value = ();

    fn deserialize<D: de::Deserializer<'de>>(self, deserializer: D) -> Result<(), D::Error> {
        deserializer.deserialize_any(self)
    }
}

impl<'de> Visitor<'de> for Walk<'_, 'de> {
    type Value = ();

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("a JSON object")
    }

    fn visit_map<A: MapAccess<'de>>(mut self, mut map: A) -> Result<(), A::Error> {
        let node = self.node;
        while let Some(child) = map.next_key_seed(KeySeed(node))? {
            match child {
                Some(child) if self.one_pass && child.node.is_descended() => {
                    map.next_value_seed(self.descend(&child.node, self.listing))?;
                }
                Some(child) => {
                    let value = map.next_value()?;
                    self.take(&child.node, value, self.listing)?;
                }
                None => {
                    map.next_value::<IgnoredAny>()?;
                }
            }
        }
        Ok(())
    }

    fn visit_seq<A: SeqAccess<'de>>(mut self, mut seq: A) -> Result<(), A::Error> {
        let node = self.node;
        let every = node.children.iter().find(|c| c.token == EVERY_ELEMENT);
        if let Some(every) = every {
            for &field in &every.node.list_fields {
                if let Some(items) = self.items.get_mut(field) {
                    items.get_or_insert_with(Vec::new);
                }
            }
        }
        for index in 0.. {
            let child = node.element(index);
            let read = match (child, every) {
                (None, None) => seq.next_element::<IgnoredAny>()?.is_some(),
                (Some(target), None) | (None, Some(target))
                    if self.one_pass && target.node.is_descended() =>
                {
                    let listing = self.listing || every.is_some();
                    seq.next_element_seed(self.descend(&target.node, listing))?
                        .is_some()
                }
                _ => match seq.next_element()? {
                    Some(value) => {
                        if let Some(child) = child {
                            self.take(&child.node, value, self.listing)?;
                        }
                        if let Some(every) = every {
                            self.take(&every.node, value, true)?;
                        }
                        true
                    }
                    None => false,
                },
            };
            if !read {
                break;
            }
        }
        Ok(())
    }

    fn visit_unit<E>(self) -> Result<(), E> {
        Ok(())
    }

    fn visit_bool<E>(self, _: bool) -> Result<(), E> {
        Ok(())
    }

    fn visit_i64<E>(self, _: i64) -> Result<(), E> {
        Ok(())
    }

    fn visit_u64<E>(self, _: u64) -> Result<(), E> {
        Ok(())
    }

    fn visit_f64<E>(self, _: f64) -> Result<(), E> {
        Ok(())
    }

    fn visit_str<E>(self, _: &str) -> Result<(), E> {
        Ok(())
    }
}

struct KeySeed<'s>(&'s Node);

impl<'de, 's> DeserializeSeed<'de> for KeySeed<'s> {
    type Value = Option<&'s Child>;

    fn deserialize<D: de::Deserializer<'de>>(
        self,
        deserializer: D,
    ) -> Result<Self::Value, D::Error> {
        deserializer.deserialize_str(self)
    }
}

impl<'de, 's> Visitor<'de> for KeySeed<'s> {
    type Value = Option<&'s Child>;

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("an object key")
    }

    fn visit_str<E: de::Error>(self, key: &str) -> Result<Self::Value, E> {
        Ok(self.0.children.iter().find(|c| c.token == key))
    }
}

/// Walks a record along the paths of every node in `nodes` at once, since an
/// array element can be named by its index and by `-`.
struct Unknown<'s, 'u> {
    nodes: Vec<&'s Node>,
    pointer: String,
    unknown: &'u mut Vec<String>,
}

impl<'s> Unknown<'s, '_> {
    fn children(&self, names: impl Fn(&Child) -> bool) -> Vec<&'s Node> {
        self.nodes
            .iter()
            .flat_map(|node| &node.children)
            .filter(|child| names(child))
            .map(|child| &child.node)
            .collect()
    }

    fn descend(&mut self, nodes: Vec<&'s Node>, token: &str) -> Unknown<'s, '_> {
        let token = token.replace('~', "~0").replace('/', "~1");
        Unknown {
            nodes,
            pointer: format!("{}/{token}", self.pointer),
            unknown: self.unknown,
        }
    }
}

fn is_read_whole(nodes: &[&Node]) -> bool {
    nodes.iter().any(|node| !node.fields.is_empty())
}

impl<'de> DeserializeSeed<'de> for Unknown<'_, '_> {
    type Value = ();

    fn deserialize<D: de::Deserializer<'de>>(self, deserializer: D) -> Result<(), D::Error> {
        deserializer.deserialize_any(self)
    }
}

impl<'de> Visitor<'de> for Unknown<'_, '_> {
    type Value = ();

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("a JSON object")
    }

    fn visit_map<A: MapAccess<'de>>(mut self, mut map: A) -> Result<(), A::Error> {
        while let Some(key) = map.next_key::<Cow<'de, str>>()? {
            let nodes = self.children(|child| child.token == key);
            if nodes.is_empty() {
                let pointer = self.descend(nodes, &key).pointer;
                self.unknown.push(pointer);
                map.next_value::<IgnoredAny>()?;
            } else if is_read_whole(&nodes) {
                map.next_value::<IgnoredAny>()?;
            } else {
                map.next_value_seed(self.descend(nodes, &key))?;
            }
        }
        Ok(())
    }

    fn visit_seq<A: SeqAccess<'de>>(mut self, mut seq: A) -> Result<(), A::Error> {
        for index in 0.. {
            let nodes =
                self.children(|child| child.index == Some(index) || child.token == EVERY_ELEMENT);
            let read = if nodes.is_empty() || is_read_whole(&nodes) {
                seq.next_element::<IgnoredAny>()?.is_some()
            } else {
                let by_index = self.nodes.iter().any(|node| node.element(index).is_some());
                let token = if by_index {
                    index.to_string()
                } else {
                    EVERY_ELEMENT.to_owned()
                };
                seq.next_element_seed(self.descend(nodes, &token))?
                    .is_some()
            };
            if !read {
                break;
            }
        }
        Ok(())
    }

    fn visit_unit<E>(self) -> Result<(), E> {
        Ok(())
    }

    fn visit_bool<E>(self, _: bool) -> Result<(), E> {
        Ok(())
    }

    fn visit_i64<E>(self, _: i64) -> Result<(), E> {
        Ok(())
    }

    fn visit_u64<E>(self, _: u64) -> Result<(), E> {
        Ok(())
    }

    fn visit_f64<E>(self, _: f64) -> Result<(), E> {
        Ok(())
    }

    fn visit_str<E>(self, _: &str) -> Result<(), E> {
        Ok(())
    }
}
