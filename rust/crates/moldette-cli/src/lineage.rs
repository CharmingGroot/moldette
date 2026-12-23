use moldette::config::{
    Lineage, LineageCondition, LineageField, LineagePath, LineageRead, LineageSource, TestEntry,
};
use serde_json::{Value, json};

pub(crate) fn to_json(lineage: &Lineage) -> Value {
    json!({
        "schema": lineage.schema(),
        "version": lineage.version(),
        "fields": lineage.fields().iter().map(field).collect::<Vec<_>>(),
    })
}

fn field(field: &LineageField) -> Value {
    json!({
        "name": field.name(),
        "source": source(field.source()),
        "reads": field.reads().iter().map(read).collect::<Vec<_>>(),
        "ops": field.ops(),
        "default": field.default(),
        "when": field.when().map(condition),
    })
}

fn condition(entry: &LineageCondition) -> Value {
    let list = |conditions: &[LineageCondition]| -> Vec<Value> {
        conditions.iter().map(condition).collect()
    };
    let tested = match entry {
        LineageCondition::Test(tested) => tested,
        LineageCondition::All(conditions) => return json!({ "all": list(conditions) }),
        LineageCondition::Any(conditions) => return json!({ "any": list(conditions) }),
        _ => return Value::Null,
    };
    let (key, test) = match tested.test() {
        TestEntry::Equals(text) => ("equals", json!(text)),
        TestEntry::In(texts) => ("in", json!(texts)),
        TestEntry::Matches(pattern) => ("matches", json!(pattern)),
        TestEntry::Exists(expected) => ("exists", json!(expected)),
        TestEntry::Compare { comparison, number } => (comparison.key(), json!(number)),
        _ => ("test", Value::Null),
    };
    json!({
        "field": tested.field(),
        "ops": tested.ops(),
        key: test,
        "origin": tested.origin().iter().map(path).collect::<Vec<_>>(),
    })
}

fn source(source: &LineageSource) -> Value {
    match source {
        LineageSource::From => json!("from"),
        LineageSource::Coalesce => json!("coalesce"),
        LineageSource::Constant(value) => json!({ "constant": value }),
        LineageSource::Template(template) => json!({ "template": template }),
        LineageSource::SameName => json!("same_name"),
        LineageSource::Absent => json!("absent"),
        _ => Value::Null,
    }
}

fn read(read: &LineageRead) -> Value {
    json!({
        "field": read.field(),
        "fallback": read.is_fallback(),
        "origin": read.origin().iter().map(path).collect::<Vec<_>>(),
    })
}

fn path(path: &LineagePath) -> Value {
    json!({ "format": path.format(), "path": path.path() })
}
