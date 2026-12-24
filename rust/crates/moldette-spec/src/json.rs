//! The JSON representation of responses.
//!
//! A response is one object whose `status` is `ok`, `malformed`,
//! `missing_required` or `emptied`:
//!
//! - `ok`: `fields`, the mapped fields in schema order, and `emptied`, the
//!   names of the fields whose text gave no value.
//! - `malformed`: `reason`.
//! - `missing_required`: `fields`, the names of the required fields without a
//!   value, and `emptied`, the names of every emptied field.
//! - `emptied`: `fields`, the names of the fields.
//!
//! When there are emptied fields, `emptied_by` follows their names: an object
//! of what gave no value for each, the name of an op, `type` for the
//! conversion to the field type or `max_items` (#157).
//!
//! A response other than `ok` can name its record with `record`, a number.
//!
//! Values are JSON strings, numbers and booleans, and a list field is an array
//! of them. An item of a list field that could not be converted is named
//! `field[index]` among the emptied fields. A float that is not finite
//! is a string (`"NaN"`, `"inf"`, `"-inf"`), an IP address is its text, and a
//! timestamp is RFC 3339 text with its offset, or an object of `nanos`,
//! `offset_seconds` and `seconds` when RFC 3339 cannot represent it.
//!
//! The types implement `serde::Serialize`, so any serde serializer accepts
//! them; the representation is chosen for JSON.

use moldette_core::{
    EmptiedField, Explain, ExplainClassifier, ExplainCondition, ExplainRead, ExplainSource,
    ExplainStep, Mapped, Response, Timestamp, Value,
};
use serde_core::ser::{Error, SerializeMap, SerializeStruct};
use serde_core::{Serialize, Serializer};
use time::format_description::well_known::Rfc3339;
use time::{OffsetDateTime, UtcOffset};

/// A response in its JSON representation, with an optional `explain` entry.
#[derive(Debug, Clone, Copy)]
pub struct JsonResponse<'r, 'a> {
    response: &'r Response<'a>,
    record: Option<usize>,
    explain: Option<Option<&'r Explain<'a>>>,
}

impl<'r, 'a> JsonResponse<'r, 'a> {
    pub fn new(response: &'r Response<'a>) -> Self {
        Self {
            response,
            record: None,
            explain: None,
        }
    }

    /// Adds an `explain` entry after the response, `null` when `explain` is
    /// `None`.
    pub fn with_explain(response: &'r Response<'a>, explain: Option<&'r Explain<'a>>) -> Self {
        Self {
            response,
            record: None,
            explain: Some(explain),
        }
    }

    /// Adds `record`, the number of the record in its input counting from 1,
    /// to a response other than `ok` (#250).
    pub fn record(self, record: usize) -> Self {
        Self {
            record: Some(record),
            ..self
        }
    }
}

impl Serialize for JsonResponse<'_, '_> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut map = serializer.serialize_map(None)?;
        match self.response {
            Response::Ok(mapped) => {
                map.serialize_entry("status", "ok")?;
                map.serialize_entry("fields", &Fields(mapped))?;
                emptied_entries(&mut map, "emptied", || mapped.emptied())?;
            }
            Response::Malformed(malformed) => {
                map.serialize_entry("status", "malformed")?;
                map.serialize_entry("reason", malformed.reason())?;
            }
            Response::MissingRequired(missing) => {
                map.serialize_entry("status", "missing_required")?;
                map.serialize_entry("fields", missing.fields())?;
                emptied_entries(&mut map, "emptied", || missing.emptied().iter())?;
            }
            Response::Emptied(fields) => {
                map.serialize_entry("status", "emptied")?;
                emptied_entries(&mut map, "fields", || fields.iter())?;
            }
        }
        if let (Some(record), false) = (self.record, matches!(self.response, Response::Ok(_))) {
            map.serialize_entry("record", &record)?;
        }
        if let Some(explain) = self.explain {
            map.serialize_entry("explain", &explain.map(JsonExplain::new))?;
        }
        map.end()
    }
}

/// A value in its JSON representation.
#[derive(Debug, Clone, Copy)]
pub struct JsonValue<'v, 'a>(&'v Value<'a>);

impl<'v, 'a> JsonValue<'v, 'a> {
    pub fn new(value: &'v Value<'a>) -> Self {
        Self(value)
    }
}

impl Serialize for JsonValue<'_, '_> {
    #[deny(
        clippy::wildcard_enum_match_arm,
        reason = "a new variant needs an arm of its own (#353)"
    )]
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self.0 {
            Value::Str(text) => serializer.serialize_str(text),
            Value::Int(number) => serializer.serialize_i64(*number),
            Value::Float(number) if number.is_finite() => serializer.serialize_f64(*number),
            Value::Float(number) => serializer.collect_str(number),
            Value::Bool(flag) => serializer.serialize_bool(*flag),
            Value::Timestamp(timestamp) => match rfc3339(timestamp) {
                Some(text) => serializer.serialize_str(&text),
                None => {
                    let mut parts = serializer.serialize_struct("Timestamp", 3)?;
                    parts.serialize_field("nanos", &timestamp.nanos())?;
                    parts.serialize_field("offset_seconds", &timestamp.offset_seconds())?;
                    parts.serialize_field("seconds", &timestamp.seconds())?;
                    parts.end()
                }
            },
            Value::Ip(address) => serializer.collect_str(address),
            Value::List(items) => serializer.collect_seq(items.iter().map(JsonValue::new)),
            _ => Err(S::Error::custom("value of an unknown type")),
        }
    }
}

fn rfc3339(timestamp: &Timestamp) -> Option<String> {
    let offset = UtcOffset::from_whole_seconds(timestamp.offset_seconds()).ok()?;
    OffsetDateTime::from_unix_timestamp(timestamp.seconds())
        .ok()?
        .replace_nanosecond(timestamp.nanos())
        .ok()?
        .checked_to_offset(offset)?
        .format(&Rfc3339)
        .ok()
}

/// How each field of a record was filled, in its JSON representation: an
/// object of `classifiers` (when there are any), `fields`, `schema` and
/// `version`.
#[derive(Debug, Clone, Copy)]
pub struct JsonExplain<'r, 'a>(&'r Explain<'a>);

impl<'r, 'a> JsonExplain<'r, 'a> {
    pub fn new(explain: &'r Explain<'a>) -> Self {
        Self(explain)
    }
}

impl Serialize for JsonExplain<'_, '_> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut map = serializer.serialize_struct("Explain", 4)?;
        if self.0.classifiers().is_empty() {
            map.skip_field("classifiers")?;
        } else {
            let classifiers = Seq(self.0.classifiers(), ExplainClassifierJson);
            map.serialize_field("classifiers", &classifiers)?;
        }
        map.serialize_field("fields", &Seq(self.0.fields(), ExplainFieldJson))?;
        map.serialize_field("schema", self.0.schema())?;
        map.serialize_field("version", &self.0.version())?;
        map.end()
    }
}

struct ExplainClassifierJson<'r, 'a>(&'r ExplainClassifier<'a>);

impl Serialize for ExplainClassifierJson<'_, '_> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut map = serializer.serialize_struct("ExplainClassifier", 4)?;
        if self.0.conditions().is_empty() {
            map.skip_field("conditions")?;
        } else {
            let conditions = Seq(self.0.conditions(), ExplainConditionJson);
            map.serialize_field("conditions", &conditions)?;
        }
        map.serialize_field("reads", &Seq(self.0.reads(), ExplainReadJson))?;
        map.serialize_field("rule", &self.0.rule())?;
        map.serialize_field("values", &ExplainValuesJson(self.0))?;
        map.end()
    }
}

struct ExplainValuesJson<'r, 'a>(&'r ExplainClassifier<'a>);

impl Serialize for ExplainValuesJson<'_, '_> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_map(self.0.values())
    }
}

struct ExplainFieldJson<'r, 'a>(&'r moldette_core::ExplainField<'a>);

impl Serialize for ExplainFieldJson<'_, '_> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut map = serializer.serialize_struct("ExplainField", 3)?;
        if self.0.conditions().is_empty() {
            map.skip_field("conditions")?;
        } else {
            let conditions = Seq(self.0.conditions(), ExplainConditionJson);
            map.serialize_field("conditions", &conditions)?;
        }
        map.serialize_field("name", self.0.name())?;
        map.serialize_field("reads", &Seq(self.0.reads(), ExplainReadJson))?;
        map.end()
    }
}

struct ExplainConditionJson<'r, 'a>(&'r ExplainCondition<'a>);

impl Serialize for ExplainConditionJson<'_, '_> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut map = serializer.serialize_struct("ExplainCondition", 5)?;
        if let Some(expression) = self.0.expression() {
            map.serialize_field("expr", expression)?;
            map.serialize_field("holds", &self.0.holds())?;
            map.serialize_field("reads", &Seq(self.0.reads(), ExplainReadJson))?;
            map.serialize_field("rule", &self.0.rule())?;
            map.serialize_field("steps", &Seq(self.0.steps(), ExplainStepJson))?;
            return map.end();
        }
        map.serialize_field("field", &self.0.field())?;
        map.serialize_field("holds", &self.0.holds())?;
        map.serialize_field("rule", &self.0.rule())?;
        if self.0.steps().is_empty() {
            map.skip_field("steps")?;
        } else {
            map.serialize_field("steps", &Seq(self.0.steps(), ExplainStepJson))?;
        }
        map.serialize_field("text", &self.0.text())?;
        map.end()
    }
}

struct ExplainReadJson<'r, 'a>(&'r ExplainRead<'a>);

impl Serialize for ExplainReadJson<'_, '_> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut map = serializer.serialize_struct("ExplainRead", 5)?;
        match self.0.element() {
            Some(element) => map.serialize_field("element", &element)?,
            None => map.skip_field("element")?,
        }
        map.serialize_field("source", &ExplainSourceJson(self.0.source()))?;
        map.serialize_field("steps", &Seq(self.0.steps(), ExplainStepJson))?;
        map.serialize_field("text", &self.0.text())?;
        map.serialize_field("value", &self.0.value().map(JsonValue::new))?;
        map.end()
    }
}

struct ExplainSourceJson<'r, 'a>(&'r ExplainSource<'a>);

impl Serialize for ExplainSourceJson<'_, '_> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self.0 {
            ExplainSource::Field(name) => {
                let mut map = serializer.serialize_map(Some(1))?;
                map.serialize_entry("field", name)?;
                map.end()
            }
            ExplainSource::Constant => serializer.serialize_str("constant"),
            ExplainSource::Template(template) => {
                let mut map = serializer.serialize_map(Some(1))?;
                map.serialize_entry("template", template)?;
                map.end()
            }
            ExplainSource::Expression(text) => {
                let mut map = serializer.serialize_map(Some(1))?;
                map.serialize_entry("expr", text)?;
                map.end()
            }
            _ => serializer.serialize_none(),
        }
    }
}

struct ExplainStepJson<'r, 'a>(&'r ExplainStep<'a>);

impl Serialize for ExplainStepJson<'_, '_> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut map = serializer.serialize_struct("ExplainStep", 2)?;
        map.serialize_field("op", self.0.op())?;
        map.serialize_field("output", &self.0.output())?;
        map.end()
    }
}

struct Fields<'r, 'a>(&'r Mapped<'a>);

impl Serialize for Fields<'_, '_> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_map(
            self.0
                .iter()
                .map(|(name, value)| (name, JsonValue::new(value))),
        )
    }
}

/// Writes the names of `emptied` as `key`, then `emptied_by` unless there are
/// none (#157).
fn emptied_entries<'r, 'a: 'r, M, I>(
    map: &mut M,
    key: &str,
    emptied: impl Fn() -> I,
) -> Result<(), M::Error>
where
    M: SerializeMap,
    I: Iterator<Item = &'r EmptiedField<'a>>,
{
    map.serialize_entry(key, &Names(&emptied))?;
    if emptied().next().is_some() {
        map.serialize_entry("emptied_by", &Causes(&emptied))?;
    }
    Ok(())
}

struct Names<'f, F>(&'f F);

impl<'r, 'a: 'r, F, I> Serialize for Names<'_, F>
where
    F: Fn() -> I,
    I: Iterator<Item = &'r EmptiedField<'a>>,
{
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_seq((self.0)().map(EmptiedField::name))
    }
}

struct Causes<'f, F>(&'f F);

impl<'r, 'a: 'r, F, I> Serialize for Causes<'_, F>
where
    F: Fn() -> I,
    I: Iterator<Item = &'r EmptiedField<'a>>,
{
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_map((self.0)().map(|field| (field.name(), field.by())))
    }
}

struct Seq<'r, T, F>(&'r [T], F);

impl<'r, T, F, J> Serialize for Seq<'r, T, F>
where
    F: Fn(&'r T) -> J,
    J: Serialize,
{
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_seq(self.0.iter().map(&self.1))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use moldette_core::{ExplainField, Malformed, MissingRequired};
    use serde_json::json;

    fn to_json(value: &impl Serialize) -> serde_json::Value {
        serde_json::to_value(value).expect("JSON")
    }

    fn text(value: &impl Serialize) -> String {
        serde_json::to_string(value).expect("JSON")
    }

    #[test]
    fn responses_put_the_status_first_and_fields_in_schema_order() {
        let mut mapped = Mapped::new();
        mapped.insert("id", Value::Str("A-1".into()));
        mapped.insert("amount", Value::Float(2.5));
        mapped.mark_emptied("paid", "extract");
        let response = Response::Ok(mapped);
        assert_eq!(
            text(&JsonResponse::new(&response)),
            r#"{"status":"ok","fields":{"id":"A-1","amount":2.5},"emptied":["paid"],"emptied_by":{"paid":"extract"}}"#
        );
        assert_eq!(
            text(&JsonResponse::with_explain(&response, None)),
            r#"{"status":"ok","fields":{"id":"A-1","amount":2.5},"emptied":["paid"],"emptied_by":{"paid":"extract"},"explain":null}"#
        );
    }

    #[test]
    fn responses_other_than_ok_name_their_reason_or_fields() {
        let cases = [
            (
                Response::MissingRequired(MissingRequired::new(
                    vec!["id".into()],
                    vec![
                        EmptiedField::new("id", "extract"),
                        EmptiedField::new("paid", "type"),
                    ],
                )),
                r#"{"status":"missing_required","fields":["id"],"emptied":["id","paid"],"emptied_by":{"id":"extract","paid":"type"}}"#,
            ),
            (
                Response::Emptied(vec![EmptiedField::new("total", "type")]),
                r#"{"status":"emptied","fields":["total"],"emptied_by":{"total":"type"}}"#,
            ),
            (
                Response::Malformed(Malformed::new("unexpected end")),
                r#"{"status":"malformed","reason":"unexpected end"}"#,
            ),
        ];
        for (response, expected) in cases {
            assert_eq!(text(&JsonResponse::new(&response)), expected);
        }
    }

    #[test]
    fn record_is_added_before_explain_unless_the_response_is_ok() {
        let malformed = Response::Malformed(Malformed::new("unexpected end"));
        assert_eq!(
            text(&JsonResponse::with_explain(&malformed, None).record(3)),
            r#"{"status":"malformed","reason":"unexpected end","record":3,"explain":null}"#
        );
        assert_eq!(
            text(&JsonResponse::new(&Response::Ok(Mapped::new())).record(3)),
            r#"{"status":"ok","fields":{},"emptied":[]}"#
        );
    }

    #[test]
    fn explain_lists_each_read_with_its_steps_and_value() {
        let mut read = ExplainRead::new(ExplainSource::Field("total".into()), Some("12.50".into()));
        read.push(ExplainStep::new("float", Some("12.5".into())));
        read.set_value(Value::Float(12.5));
        let mut total = ExplainField::new("total");
        total.push(read);
        let mut region = ExplainField::new("region");
        region.push(ExplainRead::new(ExplainSource::Constant, None));
        let mut tags = ExplainField::new("tags");
        tags.push(ExplainRead::with_element(
            ExplainSource::Field("tags".into()),
            "gift".into(),
            1,
        ));
        let mut refund = ExplainField::new("refund");
        let mut kind = ExplainCondition::new(0, "kind", Some("Charge".into()));
        kind.push(ExplainStep::new("lowercase", Some("charge".into())));
        refund.push_condition(kind);
        let mut voided = ExplainCondition::new(1, "voided", None);
        voided.set_holds(true);
        refund.push_condition(voided);
        let mut explain = Explain::new("order", 2);
        explain.push(total);
        explain.push(region);
        explain.push(tags);
        explain.push(refund);
        assert_eq!(
            text(&JsonExplain::new(&explain)),
            concat!(
                r#"{"fields":[{"name":"total","reads":[{"source":{"field":"total"},"#,
                r#""steps":[{"op":"float","output":"12.5"}],"text":"12.50","value":12.5}]},"#,
                r#"{"name":"region","reads":[{"source":"constant","steps":[],"text":null,"value":null}]},"#,
                r#"{"name":"tags","reads":[{"element":1,"source":{"field":"tags"},"steps":[],"text":"gift","value":null}]},"#,
                r#"{"conditions":[{"field":"kind","holds":false,"rule":0,"steps":[{"op":"lowercase","output":"charge"}],"text":"Charge"},"#,
                r#"{"field":"voided","holds":true,"rule":1,"text":null}],"name":"refund","reads":[]}],"#,
                r#""schema":"order","version":2}"#
            )
        );
    }

    fn timestamp(seconds: i64, nanos: u32, offset_seconds: i32) -> serde_json::Value {
        to_json(&JsonValue::new(&Value::Timestamp(
            Timestamp::new(seconds, nanos, offset_seconds).expect("valid timestamp"),
        )))
    }

    #[test]
    fn timestamp_keeps_offset_and_fraction_in_rfc3339() {
        assert_eq!(
            timestamp(1_794_994_200, 250_000_000, 9 * 3600),
            json!("2026-11-18T18:30:00.25+09:00")
        );
    }

    #[test]
    fn timestamp_outside_rfc3339_keeps_its_parts() {
        let parts = |seconds: i64, offset_seconds: i32| json!({ "seconds": seconds, "nanos": 0, "offset_seconds": offset_seconds });
        assert_eq!(timestamp(0, 0, 30), parts(0, 30));
        assert_eq!(timestamp(253_402_300_800, 0, 0), parts(253_402_300_800, 0));
    }

    #[test]
    fn non_finite_float_is_written_as_text() {
        let value = |number| to_json(&JsonValue::new(&Value::Float(number)));
        assert_eq!(value(f64::NAN), json!("NaN"));
        assert_eq!(value(f64::NEG_INFINITY), json!("-inf"));
        assert_eq!(value(2.5), json!(2.5));
    }

    #[test]
    fn integers_booleans_and_ip_addresses_keep_their_kind() {
        let value = |value: Value<'static>| to_json(&JsonValue::new(&value));
        assert_eq!(value(Value::Int(-7)), json!(-7));
        assert_eq!(value(Value::Bool(false)), json!(false));
        let address = "2001:db8::1".parse().expect("IPv6 address");
        assert_eq!(value(Value::Ip(address)), json!("2001:db8::1"));
        assert_eq!(
            value(Value::List(vec![Value::Int(80), Value::Int(443)])),
            json!([80, 443])
        );
        assert_eq!(value(Value::List(Vec::new())), json!([]));
    }

    #[test]
    fn public_types_are_send_and_sync() {
        fn assert_send_sync<T: Send + Sync>() {}
        assert_send_sync::<JsonResponse<'_, '_>>();
        assert_send_sync::<JsonValue<'_, '_>>();
        assert_send_sync::<JsonExplain<'_, '_>>();
    }
}
