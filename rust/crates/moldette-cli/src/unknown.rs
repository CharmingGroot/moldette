use std::collections::BTreeMap;
use std::collections::btree_map::Entry;

const MAX_NAMES: usize = 1000;

/// The fields that the configuration does not name, each with the number of
/// records that have it and the first of them (#252).
#[derive(Default)]
pub(crate) struct UnknownFields {
    fields: BTreeMap<String, Seen>,
    has_more: bool,
}

struct Seen {
    records: u64,
    first: usize,
}

impl UnknownFields {
    pub(crate) fn add(&mut self, record: usize, names: Vec<String>) {
        for name in names {
            self.count(name, 1, record);
        }
    }

    /// Adds the fields of later records.
    pub(crate) fn merge(&mut self, later: Self) {
        self.has_more |= later.has_more;
        let mut later: Vec<_> = later.fields.into_iter().collect();
        later.sort_by_key(|(_, seen)| seen.first);
        for (name, seen) in later {
            self.count(name, seen.records, seen.first);
        }
    }

    fn count(&mut self, name: String, records: u64, first: usize) {
        let is_full = self.fields.len() >= MAX_NAMES;
        match self.fields.entry(name) {
            Entry::Occupied(mut seen) => seen.get_mut().records += records,
            Entry::Vacant(_) if is_full => self.has_more = true,
            Entry::Vacant(vacant) => {
                vacant.insert(Seen { records, first });
            }
        }
    }

    /// One line per field in the order of their first records. Control
    /// characters of a name are escaped.
    pub(crate) fn lines(&self) -> Vec<String> {
        let mut fields: Vec<_> = self.fields.iter().collect();
        fields.sort_by_key(|(_, seen)| seen.first);
        let mut lines: Vec<String> = fields
            .into_iter()
            .map(|(name, Seen { records, first })| {
                let name: String = name
                    .chars()
                    .flat_map(|c| {
                        let escaped = c.is_control().then(|| c.escape_default());
                        let plain = escaped.is_none().then_some(c);
                        escaped.into_iter().flatten().chain(plain)
                    })
                    .collect();
                let noun = if *records == 1 { "record" } else { "records" };
                format!("unknown field: {name} in {records} {noun}, first in record {first}")
            })
            .collect();
        if self.has_more {
            lines.push(format!("more than {MAX_NAMES} unknown fields"));
        }
        lines
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_records_in_the_order_of_first_records() {
        let mut fields = UnknownFields::default();
        fields.add(2, vec!["/b".into()]);
        let mut later = UnknownFields::default();
        later.add(5, vec!["/a".into(), "/b".into()]);
        fields.merge(later);
        assert_eq!(
            fields.lines(),
            [
                "unknown field: /b in 2 records, first in record 2",
                "unknown field: /a in 1 record, first in record 5",
            ]
        );
    }

    #[test]
    fn keeps_the_first_names_and_says_that_there_are_more() {
        let mut fields = UnknownFields::default();
        for record in 1..=MAX_NAMES + 1 {
            fields.add(record, vec![format!("/{record}")]);
        }
        fields.add(MAX_NAMES + 2, vec!["/1".into()]);
        let lines = fields.lines();
        assert_eq!(lines.len(), MAX_NAMES + 1);
        assert_eq!(
            lines[0],
            "unknown field: /1 in 2 records, first in record 1"
        );
        assert_eq!(lines[MAX_NAMES], "more than 1000 unknown fields");
    }

    #[test]
    fn escapes_control_characters_of_names() {
        let mut fields = UnknownFields::default();
        fields.add(1, vec!["/a\n\u{1b}[31m/가".into()]);
        assert_eq!(
            fields.lines(),
            ["unknown field: /a\\n\\u{1b}[31m/가 in 1 record, first in record 1"]
        );
    }
}
