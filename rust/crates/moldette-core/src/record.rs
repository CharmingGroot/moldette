use std::borrow::Cow;

/// Fields extracted by a parser, as text. Values borrow from the raw record
/// where possible.
///
/// Absent fields are not stored. When a name is inserted more than once,
/// [`FieldRecord::get`] returns the first value. A field read from every
/// element of an array holds a list of texts instead (#150).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FieldRecord<'a> {
    fields: Vec<(Cow<'a, str>, Cow<'a, str>)>,
    lists: Vec<(Cow<'a, str>, Vec<Cow<'a, str>>)>,
}

impl<'a> FieldRecord<'a> {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn with_capacity(capacity: usize) -> Self {
        Self {
            fields: Vec::with_capacity(capacity),
            lists: Vec::new(),
        }
    }

    /// Stores the texts of a field read from every element of an array; an
    /// empty array gives an empty list, which is present.
    pub fn insert_list(&mut self, name: impl Into<Cow<'a, str>>, items: Vec<Cow<'a, str>>) {
        self.lists.push((name.into(), items));
    }

    /// The texts of a field stored with [`FieldRecord::insert_list`].
    pub fn get_list(&self, name: &str) -> Option<&[Cow<'a, str>]> {
        self.lists
            .iter()
            .find(|(n, _)| n == name)
            .map(|(_, items)| items.as_slice())
    }

    pub fn insert(&mut self, name: impl Into<Cow<'a, str>>, value: impl Into<Cow<'a, str>>) {
        self.fields.push((name.into(), value.into()));
    }

    pub fn get(&self, name: &str) -> Option<&str> {
        self.fields
            .iter()
            .find(|(n, _)| n == name)
            .map(|(_, v)| v.as_ref())
    }

    /// Like [`FieldRecord::get`], but keeps the lifetime of the raw record so
    /// that callers can pass the value on without copying it.
    pub fn get_cow(&self, name: &str) -> Option<&Cow<'a, str>> {
        self.fields.iter().find(|(n, _)| n == name).map(|(_, v)| v)
    }

    pub fn iter(&self) -> impl Iterator<Item = (&str, &str)> {
        self.fields.iter().map(|(n, v)| (n.as_ref(), v.as_ref()))
    }

    /// The number of texts and lists stored.
    pub fn len(&self) -> usize {
        self.fields.len() + self.lists.len()
    }

    pub fn is_empty(&self) -> bool {
        self.fields.is_empty() && self.lists.is_empty()
    }

    /// Removes every text and list, keeping the allocated capacity.
    pub fn clear(&mut self) {
        self.fields.clear();
        self.lists.clear();
    }

    /// Clears the record and gives its capacity a new lifetime, so that one
    /// record can be filled from raw records of different lifetimes (#223).
    pub fn recycle<'b>(mut self) -> FieldRecord<'b> {
        self.clear();
        FieldRecord {
            fields: self
                .fields
                .into_iter()
                .map(|_| -> (Cow<'b, str>, Cow<'b, str>) { unreachable!() })
                .collect(),
            lists: self
                .lists
                .into_iter()
                .map(|_| -> (Cow<'b, str>, Vec<Cow<'b, str>>) { unreachable!() })
                .collect(),
        }
    }

    pub fn into_owned(self) -> FieldRecord<'static> {
        FieldRecord {
            fields: self
                .fields
                .into_iter()
                .map(|(n, v)| (Cow::Owned(n.into_owned()), Cow::Owned(v.into_owned())))
                .collect(),
            lists: self
                .lists
                .into_iter()
                .map(|(n, items)| {
                    (
                        Cow::Owned(n.into_owned()),
                        items
                            .into_iter()
                            .map(|item| Cow::Owned(item.into_owned()))
                            .collect(),
                    )
                })
                .collect(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_string_is_a_value_and_missing_is_absent() {
        let mut record = FieldRecord::new();
        record.insert("memo", "");
        assert_eq!(record.get("memo"), Some(""));
        assert_eq!(record.get("status"), None);
    }

    #[test]
    fn lists_are_kept_apart_from_texts() {
        let mut record = FieldRecord::new();
        record.insert("host", "web-1");
        record.insert_list("ports", vec!["80".into(), "443".into()]);
        record.insert_list("tags", Vec::new());
        assert_eq!(record.get("ports"), None);
        assert_eq!(record.get_list("ports").map(<[_]>::len), Some(2));
        assert_eq!(record.get_list("tags"), Some(&[][..]));
        assert_eq!(record.get_list("host"), None);
        assert_eq!(record.clone().into_owned(), record);
        assert_eq!(record.len(), 3);
    }

    #[test]
    fn first_value_wins_for_repeated_names() {
        let mut record = FieldRecord::new();
        record.insert("a", "1");
        record.insert("a", "2");
        assert_eq!(record.get("a"), Some("1"));
        assert_eq!(record.len(), 2);
    }

    #[test]
    fn get_cow_keeps_the_raw_record_lifetime() {
        let raw = String::from("id=A-1");
        let value: Cow<'_, str> = {
            let mut record = FieldRecord::new();
            record.insert("id", &raw[3..]);
            record.get_cow("id").cloned().unwrap_or_default()
        };
        assert!(matches!(value, Cow::Borrowed("A-1")));
    }

    #[test]
    fn borrows_until_converted_to_owned() {
        let raw = String::from("id=A-1");
        let mut record = FieldRecord::new();
        record.insert("id", &raw[3..]);
        let owned: FieldRecord<'static> = record.into_owned();
        drop(raw);
        assert_eq!(owned.get("id"), Some("A-1"));
    }
}
