use moldette::{OutputSchema, Response};

/// How many `ok` records gave each field of the output schema a value.
#[derive(Clone)]
pub(crate) struct FieldCounts {
    fields: Vec<FieldCount>,
    records: u64,
}

#[derive(Clone)]
struct FieldCount {
    name: String,
    filled: u64,
    emptied: u64,
    last: usize,
}

impl FieldCounts {
    pub(crate) fn new(schema: &OutputSchema) -> Self {
        let field = |name: &str| FieldCount {
            name: name.to_owned(),
            filled: 0,
            emptied: 0,
            last: 0,
        };
        Self {
            fields: schema.fields().iter().map(|f| field(f.name())).collect(),
            records: 0,
        }
    }

    pub(crate) fn add(&mut self, record: usize, response: &Response<'_>) {
        let Response::Ok(mapped) = response else {
            return;
        };
        self.records += 1;
        let mut start = 0;
        for (name, _) in mapped.iter() {
            if let Some(i) = self.position(start, name) {
                self.fields[i].filled += 1;
                self.fields[i].last = record;
                start = i + 1;
            }
        }
        for field in mapped.emptied() {
            if let Some(i) = self.position(0, field.name()) {
                self.fields[i].emptied += 1;
            }
        }
    }

    /// Adds the counts of later records of the same schema.
    pub(crate) fn merge(&mut self, later: &Self) {
        self.records += later.records;
        for (field, later) in self.fields.iter_mut().zip(&later.fields) {
            field.filled += later.filled;
            field.emptied += later.emptied;
            field.last = field.last.max(later.last);
        }
    }

    /// One line per field in the order of the schema.
    pub(crate) fn lines(&self) -> impl Iterator<Item = String> {
        let records = self.records;
        self.fields.iter().map(move |field| {
            let (name, filled) = (&field.name, field.filled);
            let mut line = format!("field: {name} in {filled} of {records} ok records");
            if filled > 0 && filled < records {
                line += &format!(", last in record {}", field.last);
            }
            if field.emptied > 0 {
                line += &format!(", emptied in {}", field.emptied);
            }
            line
        })
    }

    /// Values follow the order of the schema, so the search starts after the
    /// field found before.
    fn position(&self, start: usize, name: &str) -> Option<usize> {
        let is_named = |field: &FieldCount| field.name == name;
        let (before, after) = self.fields.split_at(start);
        match after.iter().position(is_named) {
            Some(i) => Some(start + i),
            None => before.iter().position(is_named),
        }
    }
}

#[cfg(test)]
mod tests {
    use moldette::{EmptiedField, Field, Mapped, OutputSchema, Type, Value};

    use super::*;

    fn counts() -> FieldCounts {
        let schema = OutputSchema::builder("order", 1)
            .field(Field::new("id", Type::String))
            .field(Field::new("city", Type::String))
            .field(Field::new("total", Type::Int))
            .build();
        FieldCounts::new(&schema.expect("schema"))
    }

    fn ok(filled: &[&'static str], emptied: &[&'static str]) -> Response<'static> {
        let mut mapped = Mapped::new();
        for name in filled {
            mapped.insert(*name, Value::Int(1));
        }
        for name in emptied {
            mapped.mark_emptied(*name, "type");
        }
        Response::Ok(mapped)
    }

    #[test]
    fn counts_values_of_ok_records_in_schema_order() {
        let mut counts = counts();
        counts.add(1, &ok(&["total", "id"], &[]));
        counts.add(
            2,
            &Response::Emptied(vec![EmptiedField::new("total", "type")]),
        );
        let mut later = self::counts();
        later.add(3, &ok(&["id"], &["total"]));
        counts.merge(&later);
        assert_eq!(
            counts.lines().collect::<Vec<_>>(),
            [
                "field: id in 2 of 2 ok records",
                "field: city in 0 of 2 ok records",
                "field: total in 1 of 2 ok records, last in record 1, emptied in 1",
            ]
        );
    }
}
