use std::borrow::Cow;

use crate::Value;

/// How each output field of one record got its value, with the name and
/// version of the output schema (#39).
#[derive(Debug, Clone, PartialEq)]
pub struct Explain<'a> {
    schema: Cow<'a, str>,
    version: u32,
    classifiers: Vec<ExplainClassifier<'a>>,
    fields: Vec<ExplainField<'a>>,
}

impl<'a> Explain<'a> {
    pub fn new(schema: impl Into<Cow<'a, str>>, version: u32) -> Self {
        Self {
            schema: schema.into(),
            version,
            classifiers: Vec::new(),
            fields: Vec::new(),
        }
    }

    pub fn push_classifier(&mut self, classifier: ExplainClassifier<'a>) {
        self.classifiers.push(classifier);
    }

    pub fn push(&mut self, field: ExplainField<'a>) {
        self.fields.push(field);
    }

    pub fn schema(&self) -> &str {
        &self.schema
    }

    pub fn version(&self) -> u32 {
        self.version
    }

    /// The classifiers of the mapper in the order they ran (#320).
    pub fn classifiers(&self) -> &[ExplainClassifier<'a>] {
        &self.classifiers
    }

    /// Fields in output schema order.
    pub fn fields(&self) -> &[ExplainField<'a>] {
        &self.fields
    }

    pub fn field(&self, name: &str) -> Option<&ExplainField<'a>> {
        self.fields.iter().find(|field| field.name == name)
    }

    pub fn into_owned(self) -> Explain<'static> {
        Explain {
            schema: Cow::Owned(self.schema.into_owned()),
            version: self.version,
            classifiers: (self.classifiers.into_iter())
                .map(ExplainClassifier::into_owned)
                .collect(),
            fields: self
                .fields
                .into_iter()
                .map(ExplainField::into_owned)
                .collect(),
        }
    }
}

/// How a classifier chose its values: the reads of its text, the tests of the
/// conditions of its rules, the rule that applies and the values given (#320).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ExplainClassifier<'a> {
    conditions: Vec<ExplainCondition<'a>>,
    reads: Vec<ExplainRead<'a>>,
    rule: Option<usize>,
    values: Vec<(Cow<'a, str>, Cow<'a, str>)>,
}

impl<'a> ExplainClassifier<'a> {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn push(&mut self, read: ExplainRead<'a>) {
        self.reads.push(read);
    }

    pub fn push_condition(&mut self, condition: ExplainCondition<'a>) {
        self.conditions.push(condition);
    }

    pub fn set_rule(&mut self, rule: Option<usize>) {
        self.rule = rule;
    }

    pub fn push_value(&mut self, field: impl Into<Cow<'a, str>>, text: impl Into<Cow<'a, str>>) {
        self.values.push((field.into(), text.into()));
    }

    /// The tests of the conditions of the rules, in the order they were made.
    /// A rule whose pattern does not match is not tested.
    pub fn conditions(&self) -> &[ExplainCondition<'a>] {
        &self.conditions
    }

    /// The reads of the text, whose steps are the ops applied to it. They have
    /// no value.
    pub fn reads(&self) -> &[ExplainRead<'a>] {
        &self.reads
    }

    /// The position of the rule that applies among the rules of the
    /// classifier, counted from zero, or `None` when none does.
    pub fn rule(&self) -> Option<usize> {
        self.rule
    }

    /// The fields given, each with its text: the values of the rule, or the
    /// default values when none applies.
    pub fn values(&self) -> impl Iterator<Item = (&str, &str)> {
        (self.values.iter()).map(|(field, text)| (field.as_ref(), text.as_ref()))
    }

    pub fn into_owned(self) -> ExplainClassifier<'static> {
        let owned = |text: Cow<'a, str>| Cow::Owned(text.into_owned());
        ExplainClassifier {
            conditions: (self.conditions.into_iter())
                .map(ExplainCondition::into_owned)
                .collect(),
            reads: (self.reads.into_iter())
                .map(ExplainRead::into_owned)
                .collect(),
            rule: self.rule,
            values: (self.values.into_iter())
                .map(|(field, text)| (owned(field), owned(text)))
                .collect(),
        }
    }
}

/// The conditions tested and the reads made for one output field, in the
/// order they were tried.
#[derive(Debug, Clone, PartialEq)]
pub struct ExplainField<'a> {
    name: Cow<'a, str>,
    conditions: Vec<ExplainCondition<'a>>,
    reads: Vec<ExplainRead<'a>>,
}

impl<'a> ExplainField<'a> {
    pub fn new(name: impl Into<Cow<'a, str>>) -> Self {
        Self {
            name: name.into(),
            conditions: Vec::new(),
            reads: Vec::new(),
        }
    }

    pub fn push(&mut self, read: ExplainRead<'a>) {
        self.reads.push(read);
    }

    pub fn push_condition(&mut self, condition: ExplainCondition<'a>) {
        self.conditions.push(condition);
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    /// The tests of the conditions of each rule tried for the field, in the
    /// order they were made. The reads are those of the rule whose condition
    /// holds, or of a rule without a condition that follows them (#309). A test
    /// that `all` or `any` did not need is not listed (#318).
    pub fn conditions(&self) -> &[ExplainCondition<'a>] {
        &self.conditions
    }

    pub fn reads(&self) -> &[ExplainRead<'a>] {
        &self.reads
    }

    pub fn into_owned(self) -> ExplainField<'static> {
        ExplainField {
            name: Cow::Owned(self.name.into_owned()),
            conditions: self
                .conditions
                .into_iter()
                .map(ExplainCondition::into_owned)
                .collect(),
            reads: self
                .reads
                .into_iter()
                .map(ExplainRead::into_owned)
                .collect(),
        }
    }
}

/// A test in the condition of one rule: the source field it tests, the text
/// found there, the output of each op applied to it and whether the test
/// holds (#309); or the expression of a condition, the fields it reads and the
/// value of each function that ran (#341).
#[derive(Debug, Clone, PartialEq)]
pub struct ExplainCondition<'a> {
    rule: usize,
    field: Option<Cow<'a, str>>,
    expression: Option<Cow<'a, str>>,
    reads: Vec<ExplainRead<'a>>,
    text: Option<Cow<'a, str>>,
    steps: Vec<ExplainStep<'a>>,
    holds: bool,
}

impl<'a> ExplainCondition<'a> {
    /// A test that does not hold and has no steps yet.
    pub fn new(rule: usize, field: impl Into<Cow<'a, str>>, text: Option<Cow<'a, str>>) -> Self {
        Self {
            rule,
            field: Some(field.into()),
            expression: None,
            reads: Vec::new(),
            text,
            steps: Vec::new(),
            holds: false,
        }
    }

    /// An expression that does not hold and has no reads and steps yet (#341).
    pub fn with_expression(rule: usize, expression: impl Into<Cow<'a, str>>) -> Self {
        Self {
            rule,
            field: None,
            expression: Some(expression.into()),
            reads: Vec::new(),
            text: None,
            steps: Vec::new(),
            holds: false,
        }
    }

    pub fn push_read(&mut self, read: ExplainRead<'a>) {
        self.reads.push(read);
    }

    pub fn push(&mut self, step: ExplainStep<'a>) {
        self.steps.push(step);
    }

    pub fn set_holds(&mut self, holds: bool) {
        self.holds = holds;
    }

    /// The position of the rule among the rules of its field or classifier,
    /// counted from zero (#318).
    pub fn rule(&self) -> usize {
        self.rule
    }

    /// The field tested, or `None` for an expression.
    pub fn field(&self) -> Option<&str> {
        self.field.as_deref()
    }

    /// The text of the expression, or `None` for a test on one field.
    pub fn expression(&self) -> Option<&str> {
        self.expression.as_deref()
    }

    /// The fields the expression reads, in the order they were read. They have
    /// no steps and no value.
    pub fn reads(&self) -> &[ExplainRead<'a>] {
        &self.reads
    }

    /// The text of the field, or `None` when the record has no text for it.
    pub fn text(&self) -> Option<&str> {
        self.text.as_deref()
    }

    pub fn steps(&self) -> &[ExplainStep<'a>] {
        &self.steps
    }

    pub fn holds(&self) -> bool {
        self.holds
    }

    pub fn into_owned(self) -> ExplainCondition<'static> {
        ExplainCondition {
            rule: self.rule,
            field: self.field.map(|field| Cow::Owned(field.into_owned())),
            expression: (self.expression).map(|expression| Cow::Owned(expression.into_owned())),
            reads: (self.reads.into_iter())
                .map(ExplainRead::into_owned)
                .collect(),
            text: self.text.map(|text| Cow::Owned(text.into_owned())),
            steps: self
                .steps
                .into_iter()
                .map(ExplainStep::into_owned)
                .collect(),
            holds: self.holds,
        }
    }
}

/// One source read: the text found, the output of each op applied to it and
/// the converted value.
#[derive(Debug, Clone, PartialEq)]
pub struct ExplainRead<'a> {
    source: ExplainSource<'a>,
    element: Option<usize>,
    text: Option<Cow<'a, str>>,
    steps: Vec<ExplainStep<'a>>,
    value: Option<Value<'a>>,
}

impl<'a> ExplainRead<'a> {
    pub fn new(source: ExplainSource<'a>, text: Option<Cow<'a, str>>) -> Self {
        Self {
            source,
            element: None,
            text,
            steps: Vec::new(),
            value: None,
        }
    }

    /// A read of the item at `element` of a list field (#150).
    pub fn with_element(source: ExplainSource<'a>, text: Cow<'a, str>, element: usize) -> Self {
        Self {
            element: Some(element),
            ..Self::new(source, Some(text))
        }
    }

    pub fn push(&mut self, step: ExplainStep<'a>) {
        self.steps.push(step);
    }

    pub fn set_value(&mut self, value: Value<'a>) {
        self.value = Some(value);
    }

    pub fn source(&self) -> &ExplainSource<'a> {
        &self.source
    }

    /// The position of the list item this read converts, or `None` for a read
    /// of the source text.
    pub fn element(&self) -> Option<usize> {
        self.element
    }

    /// The text read, or `None` when the source field is not in the record.
    pub fn text(&self) -> Option<&str> {
        self.text.as_deref()
    }

    pub fn steps(&self) -> &[ExplainStep<'a>] {
        &self.steps
    }

    /// The value converted to the field's schema type, or `None` when no text
    /// was read, an op yielded no text, the conversion failed or, for a list
    /// field, the text was split into item reads.
    pub fn value(&self) -> Option<&Value<'a>> {
        self.value.as_ref()
    }

    pub fn into_owned(self) -> ExplainRead<'static> {
        ExplainRead {
            source: self.source.into_owned(),
            element: self.element,
            text: self.text.map(|text| Cow::Owned(text.into_owned())),
            steps: self
                .steps
                .into_iter()
                .map(ExplainStep::into_owned)
                .collect(),
            value: self.value.map(Value::into_owned),
        }
    }
}

/// Where a read takes its text from.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum ExplainSource<'a> {
    Field(Cow<'a, str>),
    Constant,
    /// The text a `template` writes from the fields read before it (#209).
    Template(Cow<'a, str>),
    /// The value an expression gives from the fields read before it, as text.
    /// Its steps are the functions that ran (#341).
    Expression(Cow<'a, str>),
}

impl ExplainSource<'_> {
    pub fn into_owned(self) -> ExplainSource<'static> {
        match self {
            Self::Field(name) => ExplainSource::Field(Cow::Owned(name.into_owned())),
            Self::Constant => ExplainSource::Constant,
            Self::Template(template) => ExplainSource::Template(Cow::Owned(template.into_owned())),
            Self::Expression(text) => ExplainSource::Expression(Cow::Owned(text.into_owned())),
        }
    }
}

/// The output of one op, or `None` when the op could not handle its input.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExplainStep<'a> {
    op: Cow<'a, str>,
    output: Option<Cow<'a, str>>,
}

impl<'a> ExplainStep<'a> {
    pub fn new(op: impl Into<Cow<'a, str>>, output: Option<Cow<'a, str>>) -> Self {
        Self {
            op: op.into(),
            output,
        }
    }

    pub fn op(&self) -> &str {
        &self.op
    }

    pub fn output(&self) -> Option<&str> {
        self.output.as_deref()
    }

    pub fn into_owned(self) -> ExplainStep<'static> {
        ExplainStep {
            op: Cow::Owned(self.op.into_owned()),
            output: self.output.map(|output| Cow::Owned(output.into_owned())),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn quantity<'a>(source: &'a str, text: &'a str) -> Explain<'a> {
        let mut read = ExplainRead::new(ExplainSource::Field(source.into()), Some(text.into()));
        read.push(ExplainStep::new("trim", Some(text.trim().into())));
        read.set_value(Value::Str(text.trim().into()));
        let mut field = ExplainField::new("quantity");
        field.push(ExplainRead::new(ExplainSource::Field("count".into()), None));
        field.push(read);
        let mut explain = Explain::new("order", 2);
        explain.push(field);
        explain
    }

    #[test]
    fn finds_fields_by_name() {
        let explain = quantity("qty", " 3");
        assert_eq!((explain.schema(), explain.version()), ("order", 2));
        let field = explain.field("quantity").expect("recorded field");
        assert_eq!(field.reads()[0].text(), None);
        let read = &field.reads()[1];
        assert_eq!(read.source(), &ExplainSource::Field("qty".into()));
        assert_eq!(read.text(), Some(" 3"));
        assert_eq!(read.steps()[0].op(), "trim");
        assert_eq!(read.steps()[0].output(), Some("3"));
        assert_eq!(read.value(), Some(&Value::Str("3".into())));
        assert!(explain.field("amount").is_none());
    }

    #[test]
    fn borrows_until_converted_to_owned() {
        let source = String::from("qty");
        let text = String::from(" 3");
        let owned: Explain<'static> = quantity(&source, &text).into_owned();
        drop((source, text));
        assert_eq!(owned, quantity("qty", " 3"));
    }
}
