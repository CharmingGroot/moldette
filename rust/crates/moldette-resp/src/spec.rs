use std::borrow::Cow;

use moldette_core::{EmptiedField, Mapped, MissingRequired, OutputSchema, Response, StatusCounts};

use crate::telemetry;

/// Turns [`Mapped`] records into a [`Response`] for one output schema.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RespSpec {
    schema: OutputSchema,
    strict: bool,
}

impl RespSpec {
    pub fn builder(schema: OutputSchema) -> RespSpecBuilder {
        RespSpecBuilder {
            schema,
            strict: false,
        }
    }

    pub fn schema(&self) -> &OutputSchema {
        &self.schema
    }

    /// Returns [`Response::MissingRequired`] with every required, non-deprecated
    /// field absent from `mapped`, in schema order, and the emptied fields.
    /// Otherwise, in strict mode, returns [`Response::Emptied`] with the
    /// emptied fields. Emptied fields are in schema order, followed by those
    /// outside the schema in reported order. Otherwise returns
    /// [`Response::Ok`] with `mapped` unchanged, emptied fields included.
    pub fn respond<'a>(&'a self, mapped: Mapped<'a>) -> Response<'a> {
        let missing: Vec<Cow<'a, str>> = self
            .schema
            .fields()
            .iter()
            .filter(|field| field.is_required() && !field.is_deprecated())
            .filter(|field| mapped.get(field.name()).is_none())
            .map(|field| Cow::Borrowed(field.name()))
            .collect();
        if !missing.is_empty() {
            return Response::MissingRequired(MissingRequired::new(
                missing,
                self.emptied_fields(&mapped),
            ));
        }
        if self.strict {
            let emptied = self.emptied_fields(&mapped);
            if !emptied.is_empty() {
                return Response::Emptied(emptied);
            }
        }
        Response::Ok(mapped)
    }

    /// Responds to each record in input order, as [`respond`](Self::respond)
    /// does, and counts the responses per status.
    pub fn respond_batch<'a, I>(&'a self, records: I) -> (Vec<Response<'a>>, StatusCounts)
    where
        I: IntoIterator<Item = Mapped<'a>>,
    {
        let span = telemetry::batch_span(&self.schema, self.strict);
        span.in_scope(|| {
            let responses: Vec<Response<'a>> = records
                .into_iter()
                .map(|mapped| self.respond(mapped))
                .collect();
            let counts = responses.iter().collect();
            telemetry::record_counts(&span, &counts);
            (responses, counts)
        })
    }

    fn emptied_fields<'a>(&'a self, mapped: &Mapped<'a>) -> Vec<EmptiedField<'a>> {
        let mut emptied: Vec<EmptiedField<'a>> = (self.schema.fields().iter())
            .filter_map(|field| mapped.emptied().find(|other| other.name() == field.name()))
            .cloned()
            .collect();
        for field in mapped.emptied() {
            let name = field.name();
            if self.schema.field(name).is_none() && !emptied.iter().any(|e| e.name() == name) {
                emptied.push(field.clone());
            }
        }
        emptied
    }
}

pub struct RespSpecBuilder {
    schema: OutputSchema,
    strict: bool,
}

impl RespSpecBuilder {
    /// Fails records with emptied fields as [`Response::Emptied`]. Meant for
    /// tests (#5).
    pub fn strict(mut self) -> Self {
        self.strict = true;
        self
    }

    pub fn build(self) -> RespSpec {
        RespSpec {
            schema: self.schema,
            strict: self.strict,
        }
    }
}

#[cfg(test)]
mod tests {
    use std::thread;

    use moldette_core::{Field, Timestamp, Type, Value};

    use super::*;

    fn order_builder() -> RespSpecBuilder {
        let schema = OutputSchema::builder("order", 1)
            .field(Field::new("order_id", Type::String).required())
            .field(Field::new("amount", Type::Float).required())
            .field(Field::new("coupon", Type::String).required().deprecated())
            .field(Field::new("status", Type::String))
            .field(Field::new("ordered_at", Type::Timestamp).required())
            .build()
            .expect("valid schema");
        RespSpec::builder(schema)
    }

    fn ordered_at() -> Value<'static> {
        Value::Timestamp(Timestamp::new(1_700_000_000, 0, 0).expect("valid"))
    }

    fn complete_order() -> Mapped<'static> {
        let mut mapped = Mapped::new();
        mapped.insert("order_id", Value::Str("A-1".into()));
        mapped.insert("amount", Value::Float(12.5));
        mapped.insert("ordered_at", ordered_at());
        mapped
    }

    #[test]
    fn schema_exposes_name_and_version() {
        let spec = order_builder().build();
        assert_eq!(
            (spec.schema().name(), spec.schema().version()),
            ("order", 1)
        );
    }

    #[test]
    fn strict_lists_emptied_fields_in_schema_order_then_unknown_ones() {
        let mut mapped = complete_order();
        mapped.mark_emptied("channel", "trim");
        mapped.mark_emptied("status", "lookup");
        mapped.mark_emptied("channel", "type");
        mapped.mark_emptied("coupon", "extract");

        assert_eq!(
            order_builder().strict().build().respond(mapped),
            Response::Emptied(vec![
                EmptiedField::new("coupon", "extract"),
                EmptiedField::new("status", "lookup"),
                EmptiedField::new("channel", "trim"),
            ])
        );
    }

    #[test]
    fn strict_reports_missing_required_before_emptied_fields() {
        let mut mapped = Mapped::new();
        mapped.insert("amount", Value::Float(12.5));
        mapped.mark_emptied("status", "lookup");
        mapped.mark_emptied("ordered_at", "timestamp");

        assert_eq!(
            order_builder().strict().build().respond(mapped),
            Response::MissingRequired(MissingRequired::new(
                vec!["order_id".into(), "ordered_at".into()],
                vec![
                    EmptiedField::new("status", "lookup"),
                    EmptiedField::new("ordered_at", "timestamp"),
                ]
            ))
        );
    }

    #[test]
    fn batch_of_no_records_is_empty() {
        let spec = order_builder().build();
        let (responses, counts) = spec.respond_batch(Vec::new());
        assert!(responses.is_empty());
        assert_eq!(counts, StatusCounts::default());
    }

    #[test]
    fn shared_spec_matches_single_threaded_responses() {
        let records: Vec<Mapped<'static>> = (0..64)
            .map(|i| {
                let mut mapped = Mapped::new();
                mapped.insert("amount", Value::Float(f64::from(i)));
                if i % 2 == 0 {
                    mapped.insert("order_id", Value::Str(format!("A-{i}").into()));
                }
                if i % 3 == 0 {
                    mapped.insert("ordered_at", ordered_at());
                } else if i % 5 == 0 {
                    mapped.mark_emptied("ordered_at", "type");
                }
                if i % 7 == 0 {
                    mapped.mark_emptied("status", "type");
                }
                mapped
            })
            .collect();

        for spec in [order_builder().build(), order_builder().strict().build()] {
            let expected: Vec<_> = records
                .iter()
                .map(|mapped| spec.respond(mapped.clone()))
                .collect();
            let counts: StatusCounts = expected.iter().collect();
            let expected = (expected, counts);

            thread::scope(|scope| {
                let handles: Vec<_> = (0..4)
                    .map(|_| scope.spawn(|| spec.respond_batch(records.iter().cloned())))
                    .collect();
                for handle in handles {
                    assert_eq!(handle.join().expect("thread completes"), expected);
                }
            });
        }
    }
}
