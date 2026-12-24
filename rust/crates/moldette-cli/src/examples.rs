use std::fmt::Write as _;
use std::io::{self, Write};
use std::path::Path;
use std::process::ExitCode;

use moldette::config::{Config, ExampleEntry, ExpectedStatus, ExpectedValue};
use moldette::{Context, Explain, Field, OutputSchema, Pipeline, Response, Type, Value};
use moldette_spec::json::{JsonResponse, JsonValue};
use moldette_spec::rfc3339;
use serde_json::json;

use crate::load;
use crate::run::write_failure;

const EXAMPLES_FAILED: u8 = 3;

pub(crate) fn run(
    config_path: &Path,
    examples_path: &Path,
    context: &Context,
    require_all_rules: bool,
) -> ExitCode {
    let (config, specs) = match load::config_and_specs(config_path) {
        Ok(loaded) => loaded,
        Err(code) => return code,
    };
    let examples = match load::examples(examples_path) {
        Ok(examples) => examples.examples,
        Err(code) => return code,
    };
    let pipeline = match Pipeline::from_specs(&specs) {
        Ok(pipeline) => pipeline,
        Err(err) => {
            eprintln!("error: {}: {err}", config_path.display());
            return ExitCode::FAILURE;
        }
    };
    let file = examples_path.display();
    let schema = specs.resp().map(|resp| resp.schema());
    let mut rules = ClassifierRules::new(&config);
    let mut output = String::new();
    let mut failed = 0;
    for (number, example) in (1..).zip(&examples) {
        let label = label(number, example);
        let fields = match expected_fields(example, schema) {
            Ok(fields) => fields,
            Err(name) => {
                eprintln!("error: {file}: {label}: the output schema has no field `{name}`");
                return ExitCode::FAILURE;
            }
        };
        let (response, explain) = pipeline.explain_with(&example.record, context);
        let applied = rules.add(explain.as_ref());
        let differences = differences(example, &fields, &response);
        if !differences.is_empty() {
            failed += 1;
            let _ = writeln!(output, "failed: {file}: {label}");
            for line in differences.iter().chain(&applied) {
                let _ = writeln!(output, "  {line}");
            }
        }
    }
    let missed = rules.missed();
    for rule in &missed {
        let _ = writeln!(output, "rule without an example: {rule}");
    }
    let _ = write!(
        output,
        "{} examples: {} passed, {failed} failed",
        examples.len(),
        examples.len() - failed
    );
    if rules.count() > 0 {
        let _ = write!(
            output,
            "; {} of {} classifier rules without an example",
            missed.len(),
            rules.count()
        );
    }
    output.push('\n');
    if let Err(err) = io::stdout().lock().write_all(output.as_bytes()) {
        return write_failure(&err, true);
    }
    if failed > 0 || (require_all_rules && !missed.is_empty()) {
        return ExitCode::from(EXAMPLES_FAILED);
    }
    ExitCode::SUCCESS
}

fn label(number: usize, example: &ExampleEntry) -> String {
    let mut label = match &example.name {
        Some(name) => format!("`{name}`"),
        None => format!("example {number}"),
    };
    if let Some(position) = example.position {
        label += &format!(" at line {}", position.line());
    }
    label
}

type ExpectedField<'e> = (&'e Field, &'e ExpectedValue);

/// The fields of the example in the schema, or the name of one that is not.
fn expected_fields<'e>(
    example: &'e ExampleEntry,
    schema: Option<&'e OutputSchema>,
) -> Result<Vec<ExpectedField<'e>>, &'e str> {
    example
        .fields
        .iter()
        .map(|(name, value)| {
            let field = schema.and_then(|schema| schema.field(name));
            field.map(|field| (field, value)).ok_or(name.as_str())
        })
        .collect()
}

/// One line for the status or for each field that is not as expected.
fn differences(
    example: &ExampleEntry,
    fields: &[ExpectedField<'_>],
    response: &Response<'_>,
) -> Vec<String> {
    let mapped = match response {
        Response::Ok(mapped) if example.status == ExpectedStatus::Ok => mapped,
        _ if example.status == status(response) => return Vec::new(),
        _ => {
            let response = serde_json::to_string(&JsonResponse::new(response)).unwrap_or_default();
            return vec![format!(
                "status: expected {}, got {response}",
                example.status
            )];
        }
    };
    fields
        .iter()
        .filter(|(field, expected)| !is_expected(expected, mapped.get(field.name())))
        .map(|(field, expected)| {
            let got = mapped
                .get(field.name())
                .map(|value| json!(JsonValue::new(value)).to_string());
            format!(
                "{}: expected {}, got {}",
                field.name(),
                shown(expected, field.ty()),
                got.as_deref().unwrap_or("no value")
            )
        })
        .collect()
}

fn status(response: &Response<'_>) -> ExpectedStatus {
    match response {
        Response::Ok(_) => ExpectedStatus::Ok,
        Response::Malformed(_) => ExpectedStatus::Malformed,
        Response::MissingRequired { .. } => ExpectedStatus::MissingRequired,
        Response::Emptied(_) => ExpectedStatus::Emptied,
    }
}

fn is_expected(expected: &ExpectedValue, value: Option<&Value<'_>>) -> bool {
    match (expected, value) {
        (ExpectedValue::Absent, None) => true,
        (ExpectedValue::Text(text), Some(value)) => is_value_of(text, value),
        (ExpectedValue::List(texts), Some(Value::List(values))) => {
            texts.len() == values.len()
                && (texts.iter().zip(values)).all(|(text, value)| is_value_of(text, value))
        }
        _ => false,
    }
}

#[deny(
    clippy::wildcard_enum_match_arm,
    reason = "a new variant needs an arm of its own (#353)"
)]
fn is_value_of(text: &str, value: &Value<'_>) -> bool {
    match value {
        Value::Str(value) => value == text,
        Value::Int(value) => text.parse() == Ok(*value),
        Value::Float(value) => text.parse() == Ok(*value),
        Value::Bool(value) => text.parse() == Ok(*value),
        Value::Timestamp(value) => rfc3339::parse(text) == Some(*value),
        Value::Ip(value) => text.parse() == Ok(*value),
        Value::List(_) => false,
        _ => false,
    }
}

#[deny(
    clippy::wildcard_enum_match_arm,
    reason = "a new variant needs an arm of its own (#353)"
)]
fn shown(expected: &ExpectedValue, ty: Type) -> String {
    let text = |text: &String| match ty {
        Type::Int | Type::Float | Type::Bool => text.clone(),
        Type::String | Type::Timestamp | Type::Ip => json!(text).to_string(),
        _ => json!(text).to_string(),
    };
    match expected {
        ExpectedValue::Absent => "no value".to_owned(),
        ExpectedValue::Text(value) => text(value),
        ExpectedValue::List(items) => {
            format!("[{}]", items.iter().map(text).collect::<Vec<_>>().join(","))
        }
        _ => format!("{expected:?}"),
    }
}

/// The rules of each classifier, and whether each has applied to a record.
struct ClassifierRules<'c> {
    classifiers: Vec<Vec<(Option<&'c str>, bool)>>,
}

impl<'c> ClassifierRules<'c> {
    fn new(config: &'c Config) -> Self {
        let classifiers = config.mapper.iter().flat_map(|mapper| &mapper.classifiers);
        let patterns = classifiers.map(|classifier| {
            let rules = classifier.rules.iter();
            rules.map(|rule| (rule.pattern.as_deref(), false)).collect()
        });
        Self {
            classifiers: patterns.collect(),
        }
    }

    /// Marks the rules that applied to a record and describes them.
    fn add(&mut self, explain: Option<&Explain<'_>>) -> Vec<String> {
        let classified = explain.map_or(&[][..], |explain| explain.classifiers());
        let mut applied = Vec::new();
        for (i, (rules, classified)) in self.classifiers.iter_mut().zip(classified).enumerate() {
            applied.push(match classified.rule() {
                Some(rule) => {
                    let pattern = rules.get_mut(rule).and_then(|(pattern, applied)| {
                        *applied = true;
                        *pattern
                    });
                    format!("applied: {}", describe(i, rule, pattern))
                }
                None => format!("applied: no rule of mapper.classifiers[{i}]"),
            });
        }
        applied
    }

    fn missed(&self) -> Vec<String> {
        let classifiers = self.classifiers.iter().enumerate();
        classifiers
            .flat_map(|(i, rules)| {
                let missed = rules
                    .iter()
                    .enumerate()
                    .filter(|(_, (_, applied))| !applied);
                missed.map(move |(rule, (pattern, _))| describe(i, rule, *pattern))
            })
            .collect()
    }

    fn count(&self) -> usize {
        self.classifiers.iter().map(Vec::len).sum()
    }
}

fn describe(classifier: usize, rule: usize, pattern: Option<&str>) -> String {
    let path = format!("mapper.classifiers[{classifier}].rules[{rule}]");
    match pattern {
        Some(pattern) => format!("{path}, pattern `{}`", pattern.replace('\n', "\\n")),
        None => path,
    }
}
