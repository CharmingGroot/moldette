use moldette::config::{
    Lineage, LineageCandidate, LineageClassifier, LineageCondition, LineageField, LineagePath,
    LineageRead, LineageSource, TestEntry,
};
use serde_json::{Value, json};

pub(crate) fn to_json(lineage: &Lineage) -> Value {
    let mut json = json!({
        "schema": lineage.schema(),
        "version": lineage.version(),
        "fields": lineage.fields().iter().map(field).collect::<Vec<_>>(),
    });
    if !lineage.classifiers().is_empty() {
        json["classifiers"] = lineage.classifiers().iter().map(classifier).collect();
    }
    json
}

fn classifier(classifier: &LineageClassifier) -> Value {
    json!({
        "fields": classifier.fields(),
        "source": source(classifier.source()),
        "reads": classifier.reads().iter().map(read).collect::<Vec<_>>(),
        "ops": classifier.ops(),
        "tested": classifier.tested().iter().map(read).collect::<Vec<_>>(),
    })
}

/// Adds the classifier that gives a field to the JSON of a read or a test.
fn with_classifier(mut json: Value, classifier: Option<usize>) -> Value {
    if let Some(classifier) = classifier {
        json["classifier"] = json!(classifier);
    }
    json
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
        LineageCondition::Expression(expression) => {
            let reads: Vec<_> = expression.reads().iter().map(read).collect();
            return json!({ "expr": expression.text(), "reads": reads });
        }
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
    let json = json!({
        "field": tested.field(),
        "ops": tested.ops(),
        key: test,
        "origin": tested.origin().iter().map(path).collect::<Vec<_>>(),
    });
    with_classifier(json, tested.classifier())
}

fn source(source: &LineageSource) -> Value {
    match source {
        LineageSource::From => json!("from"),
        LineageSource::Coalesce => json!("coalesce"),
        LineageSource::Constant(value) => json!({ "constant": value }),
        LineageSource::Template(template) => json!({ "template": template }),
        LineageSource::Candidates(candidates) => {
            json!({ "candidates": candidates.iter().map(candidate).collect::<Vec<_>>() })
        }
        LineageSource::Expression(text) => json!({ "expr": text }),
        LineageSource::SameName => json!("same_name"),
        LineageSource::Absent => json!("absent"),
        _ => Value::Null,
    }
}

fn candidate(candidate: &LineageCandidate) -> Value {
    json!({
        "source": source(candidate.source()),
        "reads": candidate.reads().iter().map(read).collect::<Vec<_>>(),
        "ops": candidate.ops(),
    })
}

fn read(read: &LineageRead) -> Value {
    let json = json!({
        "field": read.field(),
        "fallback": read.is_fallback(),
        "origin": read.origin().iter().map(path).collect::<Vec<_>>(),
    });
    with_classifier(json, read.classifier())
}

fn path(path: &LineagePath) -> Value {
    json!({ "format": path.format(), "path": path.path() })
}
