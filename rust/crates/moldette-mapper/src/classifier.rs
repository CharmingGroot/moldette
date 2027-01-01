use std::borrow::Cow;
use std::iter::Peekable;
use std::slice;

use moldette_core::{
    BacktrackRegex, Context, FieldRecord, RegexLimits, Spans, SpecError, StepLimitError,
    TemplatePiece,
};
use moldette_expr::Expression;

use crate::classify::Patterns;
use crate::condition::{CompiledCondition, Condition};
use crate::expression::Function;
use crate::kept::{Point, Text, apply_shared};
use crate::op::{CompiledOp, DeclaredOp, MapScratch, backtracking_pattern, invalid_argument};
use crate::ops::{Ops, apply_ops};
use crate::recorder::{Discard, Recorder};
use crate::shared::Site;
use crate::source::{Fields, Got, Read, Source};

/// Rules that give several fields at once, added to a mapper with
/// [`MapperSpecBuilder::classifier`](crate::MapperSpecBuilder::classifier)
/// (#320).
///
/// A classifier reads one text and gives the values of the first of its rules
/// that applies, or its default values when none does. The rules of the mapper
/// read the values as fields of the record.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Classifier {
    source: Source,
    via: Vec<DeclaredOp>,
    pub(crate) fields: Vec<String>,
    rules: Vec<ClassifierRule>,
    default: Vec<(String, String)>,
}

impl Classifier {
    /// Reads the text of the source field `from` and gives values to `fields`.
    /// The build fails when `fields` is empty or names a field twice, also in
    /// another classifier of the mapper.
    pub fn new(
        from: impl Into<String>,
        fields: impl IntoIterator<Item = impl Into<String>>,
    ) -> Self {
        Self::with_source(Source::Field(from.into()), fields)
    }

    /// Reads the first of the source fields `from` that is present in the
    /// record. The build fails when `from` is empty.
    pub fn coalesce(
        from: impl IntoIterator<Item = impl Into<String>>,
        fields: impl IntoIterator<Item = impl Into<String>>,
    ) -> Self {
        let from = from.into_iter().map(Into::into).collect();
        Self::with_source(Source::Coalesce(from), fields)
    }

    /// Writes `template` as [`Rule::template`](crate::Rule::template) does.
    pub fn template(
        template: impl Into<String>,
        fields: impl IntoIterator<Item = impl Into<String>>,
    ) -> Self {
        Self::with_source(Source::Template(template.into()), fields)
    }

    fn with_source(source: Source, fields: impl IntoIterator<Item = impl Into<String>>) -> Self {
        Self {
            source,
            via: Vec::new(),
            fields: fields.into_iter().map(Into::into).collect(),
            rules: Vec::new(),
            default: Vec::new(),
        }
    }

    /// Applies `ops` to the text before the patterns are matched. An op that
    /// gives no value leaves the classifier without a text. The build fails
    /// for a `split_all`.
    pub fn with_ops(mut self, ops: Ops) -> Self {
        self.via.extend(ops.into_declared());
        self
    }

    /// Adds a rule after those the classifier has. The build fails for a
    /// classifier without a rule.
    pub fn rule(mut self, rule: ClassifierRule) -> Self {
        self.rules.push(rule);
        self
    }

    /// Gives `field` the text `value` when no rule applies. The build fails
    /// when `field` is not one of the classifier or has a default already.
    pub fn default(mut self, field: impl Into<String>, value: impl Into<String>) -> Self {
        self.default.push((field.into(), value.into()));
        self
    }

    fn check_values(&self, name: &str, values: &[(String, String)]) -> Result<(), SpecError> {
        for (i, (field, _)) in values.iter().enumerate() {
            let is_repeated = values.iter().take(i).any(|(other, _)| other == field);
            if is_repeated || !self.fields.contains(field) {
                return Err(invalid_argument(name, field));
            }
        }
        Ok(())
    }

    pub(crate) fn compile(self, limits: &RegexLimits) -> Result<CompiledClassifier, SpecError> {
        let template = self.source.compile()?;
        if (self.via.iter()).any(|op| matches!(op, DeclaredOp::SplitAll(_))) {
            return Err(invalid_argument("split.index", ""));
        }
        let via = (self.via.iter())
            .map(|op| op.compile(limits))
            .collect::<Result<_, _>>()?;
        if self.fields.is_empty() {
            return Err(invalid_argument("classifier.fields", ""));
        }
        if self.rules.is_empty() {
            return Err(invalid_argument("classifier.rules", ""));
        }
        let mut linear = Vec::new();
        let mut others = Vec::new();
        let mut conditions = Vec::with_capacity(self.rules.len());
        for (index, rule) in self.rules.iter().enumerate() {
            self.check_values("classifier.values", &rule.values)?;
            let backtracking = (rule.pattern.as_ref())
                .map(|pattern| backtracking_pattern(pattern, "classifier.pattern", limits))
                .transpose()?
                .flatten();
            match (&rule.pattern, backtracking) {
                (Some(pattern), None) => linear.push((index, pattern.as_str())),
                (_, pattern) => others.push(OtherRule { index, pattern }),
            }
            let condition = rule.when.as_ref();
            conditions.push(condition.map(|when| when.compile(limits)).transpose()?);
        }
        self.check_values("classifier.default", &self.default)?;
        Ok(CompiledClassifier {
            template,
            via,
            points: Vec::new(),
            patterns: Patterns::new(&linear, "classifier", limits)?,
            others,
            conditions,
            steps: limits.backtrack_steps,
            declared: self,
        })
    }
}

/// One rule of a [`Classifier`]: a pattern, a condition or both, and the
/// values it gives. It applies when all it has hold (#320).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClassifierRule {
    pattern: Option<String>,
    when: Option<Condition>,
    values: Vec<(String, String)>,
}

impl ClassifierRule {
    /// Applies when `pattern` matches anywhere in the text of the classifier.
    /// The build fails when `pattern` is not a valid regular expression.
    pub fn new(pattern: impl Into<String>) -> Self {
        Self {
            pattern: Some(pattern.into()),
            when: None,
            values: Vec::new(),
        }
    }

    /// Applies when `condition` holds, whatever the text is and also when
    /// there is none.
    pub fn without_pattern(condition: Condition) -> Self {
        Self {
            pattern: None,
            when: Some(condition),
            values: Vec::new(),
        }
    }

    /// Applies the rule only to a record for which `condition` holds as well.
    /// It reads the fields of the record and not those of a classifier.
    pub fn when(mut self, condition: Condition) -> Self {
        self.when = Some(condition);
        self
    }

    /// Gives `field` the text `value`. A field of the classifier without a
    /// value of the rule is absent. The build fails when `field` is not one of
    /// the classifier or has a value already.
    pub fn value(mut self, field: impl Into<String>, value: impl Into<String>) -> Self {
        self.values.push((field.into(), value.into()));
        self
    }
}

#[derive(Debug, Clone)]
pub(crate) struct CompiledClassifier {
    declared: Classifier,
    template: Vec<TemplatePiece>,
    via: Vec<CompiledOp>,
    points: Vec<Point>,
    patterns: Patterns,
    others: Vec<OtherRule>,
    /// One for each rule.
    conditions: Vec<Option<CompiledCondition>>,
    steps: u64,
}

/// A rule without a pattern or with one that needs backtracking.
#[derive(Debug, Clone)]
struct OtherRule {
    index: usize,
    pattern: Option<BacktrackRegex>,
}

impl PartialEq for CompiledClassifier {
    fn eq(&self, other: &Self) -> bool {
        self.declared == other.declared
    }
}

impl Eq for CompiledClassifier {}

impl CompiledClassifier {
    pub(crate) fn field_count(&self) -> usize {
        self.declared.fields.len()
    }

    pub(crate) fn expressions_mut<'e>(
        &'e mut self,
        expressions: &mut Vec<&'e mut Expression<Function>>,
    ) {
        for condition in self.conditions.iter_mut().flatten() {
            condition.expressions_mut(expressions);
        }
    }

    /// The text and the tests of the conditions that run ops, for
    /// [`share_ops`](crate::shared::share_ops).
    pub(crate) fn sites<'s>(&'s mut self, sites: &mut Vec<Site<'s>>) {
        let source = Cow::Borrowed(&self.declared.source);
        sites.push(Site::new(source, &self.declared.via, &mut self.points));
        let declared = self.declared.rules.iter().map(|rule| rule.when.as_ref());
        for (condition, declared) in self.conditions.iter_mut().zip(declared) {
            if let (Some(condition), Some(declared)) = (condition, declared) {
                condition.sites(declared, sites);
            }
        }
    }

    /// Adds the values for the record of `fields` to `classified`.
    pub(crate) fn run<'a, R: Recorder<'a>>(
        &'a self,
        fields: Fields<'_, 'a>,
        context: &Context,
        classified: &mut FieldRecord<'a>,
        recorder: &mut R,
        scratch: &mut MapScratch,
    ) {
        recorder.classifier();
        let text = self.text(fields, context, recorder, scratch);
        let first = self.first_rule(text.as_deref(), fields, context, recorder, scratch);
        let (rule, values) = match first {
            Ok(Some(rule)) => (
                Some(rule),
                (self.declared.rules.get(rule)).map_or(&[][..], |rule| &rule.values),
            ),
            Ok(None) => (None, &self.declared.default[..]),
            Err(StepLimitError) => (None, &[][..]),
        };
        recorder.classified(rule, values);
        for (field, value) in values {
            classified.insert(field.as_str(), value.as_str());
        }
    }

    fn text<'a, 'r, R: Recorder<'a>>(
        &'a self,
        fields: Fields<'r, 'a>,
        context: &Context,
        recorder: &mut R,
        scratch: &mut MapScratch,
    ) -> Option<Cow<'r, str>>
    where
        'a: 'r,
    {
        let got = (self.declared.source).read(&self.template, fields, false, recorder)?;
        if let Some(kept) = fields.kept().filter(|_| !self.points.is_empty()) {
            let text = match got {
                Got::Read(Read::Text(text)) => Text::Whole(text),
                Got::Read(Read::Items(_)) => return None,
                Got::Detached(text) => Text::Detached(text),
            };
            return apply_shared(&self.points, &self.via, text, kept, context, scratch).ok();
        }
        match got {
            Got::Read(Read::Text(text)) => {
                apply_ops(&self.via, text, context, recorder, scratch).ok()
            }
            Got::Read(Read::Items(_)) => None,
            Got::Detached(text) => {
                let text = Cow::Borrowed(text);
                apply_ops(&self.via, text, context, &mut Discard, scratch).ok()
            }
        }
    }

    /// The first rule that applies, or an error when the patterns need more
    /// steps than the limit.
    fn first_rule<'a, R: Recorder<'a>>(
        &'a self,
        text: Option<&str>,
        fields: Fields<'_, 'a>,
        context: &Context,
        recorder: &mut R,
        scratch: &mut MapScratch,
    ) -> Result<Option<usize>, StepLimitError> {
        let mut holds = |index: usize| {
            let when = self.conditions.get(index).and_then(Option::as_ref);
            when.is_none_or(|when| when.holds(index, fields, context, recorder, scratch))
        };
        let mut others = Others {
            rules: self.others.iter().peekable(),
            text,
            steps: self.steps,
            spans: Spans::default(),
        };
        let mut first = Ok(None);
        if let Some(text) = text {
            self.patterns.find(text, |index| {
                first = others.first_before(index, &mut holds);
                if first == Ok(None) && holds(index) {
                    first = Ok(Some(index));
                }
                first != Ok(None)
            });
        }
        match first {
            Ok(None) => others.first_before(usize::MAX, &mut holds),
            decided => decided,
        }
    }

    /// The ops of the text, then those of the conditions.
    pub(crate) fn ops_mut(&mut self) -> impl Iterator<Item = &mut CompiledOp> {
        let conditions = self.conditions.iter_mut().flatten();
        (self.via.iter_mut()).chain(conditions.flat_map(CompiledCondition::ops_mut))
    }

    /// In the order of [`ops_mut`](Self::ops_mut).
    pub(crate) fn ops(&self) -> impl Iterator<Item = &CompiledOp> {
        let conditions = self.conditions.iter().flatten();
        (self.via.iter()).chain(conditions.flat_map(CompiledCondition::ops))
    }
}

/// The rules that [`Patterns`] does not hold, tried in order.
struct Others<'s> {
    rules: Peekable<slice::Iter<'s, OtherRule>>,
    text: Option<&'s str>,
    steps: u64,
    spans: Spans,
}

impl Others<'_> {
    /// The first rule left before the one at `index` that matches and for
    /// which `holds` is true.
    fn first_before(
        &mut self,
        index: usize,
        mut holds: impl FnMut(usize) -> bool,
    ) -> Result<Option<usize>, StepLimitError> {
        while let Some(rule) = self.rules.next_if(|rule| rule.index < index) {
            let matches = match (&rule.pattern, self.text) {
                (None, _) => true,
                (Some(_), None) => false,
                (Some(regex), Some(text)) => {
                    regex.find_at(text, 0, &mut self.spans, &mut self.steps)?
                }
            };
            if matches && holds(rule.index) {
                return Ok(Some(rule.index));
            }
        }
        Ok(None)
    }
}
