use std::borrow::Cow;

use moldette_core::{
    Explain, ExplainClassifier, ExplainCondition, ExplainField, ExplainRead, ExplainSource,
    ExplainStep, OutputSchema, Value,
};
use moldette_expr::value_text;
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;

use crate::coerce::rfc3339_text;
use crate::op::CompiledOp;

// One execution path for map and explain; see #39.
pub(crate) trait Recorder<'a> {
    const RECORDS: bool = true;

    /// Starts a classifier; the tests, reads and steps that follow belong to
    /// it until [`classified`](Self::classified) (#320).
    fn classifier(&mut self);

    /// Ends a classifier with the position of the rule that applies and the
    /// values given.
    fn classified(&mut self, rule: Option<usize>, values: &'a [(String, String)]);

    fn field(&mut self, name: &'a str);

    /// Starts a test on `field` in the condition of the rule at `rule` among
    /// those of the output field or the classifier; the steps that follow belong to it until
    /// [`tested`](Self::tested) (#309, #318).
    fn condition(&mut self, rule: usize, field: &'a str, text: Option<&Cow<'a, str>>);

    /// Starts the expression of the condition of the rule at `rule`; the reads
    /// and functions that follow belong to it until [`tested`](Self::tested)
    /// (#341).
    fn condition_expression(&mut self, rule: usize, text: &'a str);

    fn tested(&mut self, holds: bool);

    fn read(&mut self, field: &'a str, text: Option<&Cow<'a, str>>);

    fn constant(&mut self, value: &'a str);

    /// Records the text a `template` writes from the reads before it (#209).
    #[allow(clippy::ptr_arg)]
    fn template(&mut self, template: &'a str, text: &Cow<'a, str>);

    /// Names the source of a list read from a record list; the item reads
    /// that follow come from it (#150).
    fn items(&mut self, field: &'a str);

    /// Starts the read of the item at `index` of a list field (#150).
    #[allow(clippy::ptr_arg)]
    fn element(&mut self, index: usize, text: &Cow<'a, str>);

    fn step(&mut self, op: &'a CompiledOp, output: Option<&Cow<'a, str>>);

    fn step_time(&mut self, op: &'a CompiledOp, time: Option<&OffsetDateTime>) {
        let output = time
            .and_then(|time| time.format(&Rfc3339).ok())
            .map(Cow::Owned);
        self.step(op, output.as_ref());
    }

    fn coerced(&mut self, value: Option<&Value<'a>>);

    /// Starts the expression that gives the value of the output field; the
    /// reads and functions that follow belong to it until
    /// [`evaluated`](Self::evaluated) (#341).
    fn expression(&mut self, text: &'a str);

    fn called(&mut self, function: &'static str, value: Option<&Value<'a>>);

    /// Tells the value of the expression before its conversion to the type of
    /// the field.
    fn result(&mut self, value: &Value<'a>);

    /// Ends the expression with the value of the field.
    fn evaluated(&mut self, value: Option<&Value<'a>>);
}

pub(crate) struct Discard;

impl<'a> Recorder<'a> for Discard {
    const RECORDS: bool = false;

    fn classifier(&mut self) {}

    fn classified(&mut self, _rule: Option<usize>, _values: &'a [(String, String)]) {}

    fn field(&mut self, _name: &'a str) {}

    fn condition(&mut self, _rule: usize, _field: &'a str, _text: Option<&Cow<'a, str>>) {}

    fn condition_expression(&mut self, _rule: usize, _text: &'a str) {}

    fn tested(&mut self, _holds: bool) {}

    fn read(&mut self, _field: &'a str, _text: Option<&Cow<'a, str>>) {}

    fn constant(&mut self, _value: &'a str) {}

    fn template(&mut self, _template: &'a str, _text: &Cow<'a, str>) {}

    fn items(&mut self, _field: &'a str) {}

    fn element(&mut self, _index: usize, _text: &Cow<'a, str>) {}

    fn step(&mut self, _op: &'a CompiledOp, _output: Option<&Cow<'a, str>>) {}

    fn step_time(&mut self, _op: &'a CompiledOp, _time: Option<&OffsetDateTime>) {}

    fn coerced(&mut self, _value: Option<&Value<'a>>) {}

    fn expression(&mut self, _text: &'a str) {}

    fn called(&mut self, _function: &'static str, _value: Option<&Value<'a>>) {}

    fn result(&mut self, _value: &Value<'a>) {}

    fn evaluated(&mut self, _value: Option<&Value<'a>>) {}
}

pub(crate) struct ExplainRecorder<'a> {
    explain: Explain<'a>,
    classifier: Option<ExplainClassifier<'a>>,
    field: Option<ExplainField<'a>>,
    condition: Option<ExplainCondition<'a>>,
    read: Option<ExplainRead<'a>>,
    source: Option<ExplainSource<'a>>,
    expression: Option<ExpressionTrace<'a>>,
}

/// The expression of an output field that is evaluated.
struct ExpressionTrace<'a> {
    text: &'a str,
    steps: Vec<ExplainStep<'a>>,
    result: Option<Cow<'a, str>>,
}

impl<'a> ExplainRecorder<'a> {
    pub(crate) fn new(schema: &'a OutputSchema) -> Self {
        Self {
            explain: Explain::new(schema.name(), schema.version()),
            classifier: None,
            field: None,
            condition: None,
            read: None,
            source: None,
            expression: None,
        }
    }

    pub(crate) fn finish(mut self) -> Explain<'a> {
        self.close_field();
        self.explain
    }

    fn open_read(&mut self, read: ExplainRead<'a>) {
        self.close_read();
        self.read = Some(read);
    }

    fn close_read(&mut self) {
        let Some(read) = self.read.take() else {
            return;
        };
        if let Some(classifier) = &mut self.classifier {
            classifier.push(read);
        } else if let Some(field) = &mut self.field {
            field.push(read);
        }
    }

    fn close_field(&mut self) {
        self.close_read();
        if let Some(field) = self.field.take() {
            self.explain.push(field);
        }
    }
}

impl<'a> Recorder<'a> for ExplainRecorder<'a> {
    fn classifier(&mut self) {
        self.classifier = Some(ExplainClassifier::new());
    }

    fn classified(&mut self, rule: Option<usize>, values: &'a [(String, String)]) {
        self.close_read();
        if let Some(mut classifier) = self.classifier.take() {
            classifier.set_rule(rule);
            for (field, value) in values {
                classifier.push_value(field.as_str(), value.as_str());
            }
            self.explain.push_classifier(classifier);
        }
    }

    fn field(&mut self, name: &'a str) {
        self.close_field();
        self.field = Some(ExplainField::new(name));
    }

    fn condition(&mut self, rule: usize, field: &'a str, text: Option<&Cow<'a, str>>) {
        self.condition = Some(ExplainCondition::new(rule, field, text.cloned()));
    }

    fn condition_expression(&mut self, rule: usize, text: &'a str) {
        self.condition = Some(ExplainCondition::with_expression(rule, text));
    }

    fn tested(&mut self, holds: bool) {
        let Some(mut condition) = self.condition.take() else {
            return;
        };
        condition.set_holds(holds);
        if let Some(classifier) = &mut self.classifier {
            classifier.push_condition(condition);
        } else if let Some(field) = &mut self.field {
            field.push_condition(condition);
        }
    }

    fn read(&mut self, field: &'a str, text: Option<&Cow<'a, str>>) {
        let source = ExplainSource::Field(Cow::Borrowed(field));
        if let Some(condition) = &mut self.condition {
            condition.push_read(ExplainRead::new(source, text.cloned()));
            return;
        }
        self.source = Some(source.clone());
        self.open_read(ExplainRead::new(source, text.cloned()));
    }

    fn constant(&mut self, value: &'a str) {
        self.source = Some(ExplainSource::Constant);
        self.open_read(ExplainRead::new(
            ExplainSource::Constant,
            Some(Cow::Borrowed(value)),
        ));
    }

    fn template(&mut self, template: &'a str, text: &Cow<'a, str>) {
        let source = ExplainSource::Template(Cow::Borrowed(template));
        self.source = Some(source.clone());
        self.open_read(ExplainRead::new(source, Some(text.clone())));
    }

    fn items(&mut self, field: &'a str) {
        self.close_read();
        self.source = Some(ExplainSource::Field(Cow::Borrowed(field)));
    }

    fn element(&mut self, index: usize, text: &Cow<'a, str>) {
        if let Some(source) = self.source.clone() {
            self.open_read(ExplainRead::with_element(source, text.clone(), index));
        }
    }

    fn step(&mut self, op: &'a CompiledOp, output: Option<&Cow<'a, str>>) {
        let step = ExplainStep::new(op.name(), output.cloned());
        if let Some(condition) = &mut self.condition {
            condition.push(step);
        } else if let Some(read) = &mut self.read {
            read.push(step);
        }
    }

    fn coerced(&mut self, value: Option<&Value<'a>>) {
        if let (Some(read), Some(value)) = (&mut self.read, value) {
            read.set_value(value.clone());
        }
    }

    fn expression(&mut self, text: &'a str) {
        self.expression = Some(ExpressionTrace {
            text,
            steps: Vec::new(),
            result: None,
        });
    }

    fn called(&mut self, function: &'static str, value: Option<&Value<'a>>) {
        let output = value.and_then(|value| value_text(value.clone(), rfc3339_text));
        let step = ExplainStep::new(function, output);
        if let Some(condition) = &mut self.condition {
            condition.push(step);
        } else if let Some(expression) = &mut self.expression {
            expression.steps.push(step);
        }
    }

    fn result(&mut self, value: &Value<'a>) {
        if let Some(expression) = &mut self.expression {
            expression.result = value_text(value.clone(), rfc3339_text);
        }
    }

    fn evaluated(&mut self, value: Option<&Value<'a>>) {
        let Some(expression) = self.expression.take() else {
            return;
        };
        let source = ExplainSource::Expression(Cow::Borrowed(expression.text));
        let mut read = ExplainRead::new(source, expression.result);
        for step in expression.steps {
            read.push(step);
        }
        if let Some(value) = value {
            read.set_value(value.clone());
        }
        self.open_read(read);
    }
}
