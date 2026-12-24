use std::borrow::Cow;

use moldette_core::{Context, Field, Mapped, RegexLimits, SpecError, TemplatePiece, Type, Value};

use crate::coerce::{coerce, to_timestamp};
use crate::condition::{CompiledCondition, Condition};
use crate::op::{self, CompiledOp, DeclaredOp, MapScratch, invalid_argument};
use crate::ops::{Ops, apply_ops};
use crate::recorder::{Discard, Recorder};
use crate::source::{Fields, Got, Read, Source};
use crate::telemetry;

/// Where one output field takes its value from, and the ops applied to it.
///
/// Ops run on the text of the source in the order they are added, before the
/// text is converted to the field's schema type. An op that cannot handle its
/// input leaves the value absent (#5).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Rule {
    pub(crate) target: String,
    candidates: Vec<Candidate>,
    fallback: Option<String>,
    via: Vec<DeclaredOp>,
    default: Option<String>,
    when: Option<Condition>,
}

impl Rule {
    /// Reads the output field `target` from the source field `from`.
    pub fn new(target: impl Into<String>, from: impl Into<String>) -> Self {
        Self::with_source(target, Source::Field(from.into()))
    }

    /// Reads the first of the source fields `from` that is present in the
    /// record. The build fails when `from` is empty.
    pub fn coalesce(
        target: impl Into<String>,
        from: impl IntoIterator<Item = impl Into<String>>,
    ) -> Self {
        Self::with_source(
            target,
            Source::Coalesce(from.into_iter().map(Into::into).collect()),
        )
    }

    /// Takes `value` without reading the record.
    pub fn constant(target: impl Into<String>, value: impl Into<String>) -> Self {
        Self::with_source(target, Source::Const(value.into()))
    }

    /// Writes `template`, where `{name}` is the text of the source field
    /// `name` and `{{` and `}}` are braces. When a field it names is not in
    /// the record, no source text is read, as for an absent `from`. The build
    /// fails when a `{` is not closed, a name is empty or a `}` stands alone
    /// (#209).
    pub fn template(target: impl Into<String>, template: impl Into<String>) -> Self {
        Self::with_source(target, Source::Template(template.into()))
    }

    /// Takes the value of the first of `candidates` that gives one after its
    /// ops, those of the rule and the conversion to the field's schema type.
    /// The ops of the rule run after those of the candidate. The build fails
    /// when `candidates` is empty (#331).
    pub fn candidates(
        target: impl Into<String>,
        candidates: impl IntoIterator<Item = Candidate>,
    ) -> Self {
        Self {
            target: target.into(),
            candidates: candidates.into_iter().collect(),
            fallback: None,
            via: Vec::new(),
            default: None,
            when: None,
        }
    }

    fn with_source(target: impl Into<String>, source: Source) -> Self {
        Self::candidates(target, [Candidate::with_source(source)])
    }

    /// Reads the source field `from` when the primary source yields no value.
    /// The ops of the rule run on it as well.
    pub fn fallback(mut self, from: impl Into<String>) -> Self {
        self.fallback = Some(from.into());
        self
    }

    /// Takes `value` when no source text is read, without running the ops. A
    /// text the ops or the conversion reject still leaves the field emptied
    /// (#95). The build fails when `value` does not convert to the field's
    /// schema type.
    pub fn default(mut self, value: impl Into<String>) -> Self {
        self.default = Some(value.into());
        self
    }

    /// Applies the rule only to a record for which `condition` holds. A
    /// field takes the first of its rules, in the order they are added, that
    /// has no condition or whose condition holds, and has no value when none
    /// applies (#309).
    pub fn when(mut self, condition: Condition) -> Self {
        self.when = Some(condition);
        self
    }

    pub(crate) fn is_conditional(&self) -> bool {
        self.when.is_some()
    }

    /// Adds the ops of `ops` after those the rule has.
    pub fn with_ops(mut self, ops: Ops) -> Self {
        self.via.extend(ops.into_declared());
        self
    }

    op_methods!();

    fn push(mut self, op: DeclaredOp) -> Self {
        self.via.push(op);
        self
    }

    pub(crate) fn compile(
        self,
        field: &Field,
        limits: &RegexLimits,
    ) -> Result<CompiledRule, SpecError> {
        let when = self
            .when
            .as_ref()
            .map(|condition| condition.compile(limits))
            .transpose()?;
        let Some((first, rest)) = self.candidates.split_first() else {
            return Err(invalid_argument("candidates", ""));
        };
        let fallback = self.fallback.clone().map(Candidate::new);
        let others: Vec<_> = rest.iter().cloned().chain(fallback).collect();
        let template = first.source.compile()?;
        let templates = (others.iter())
            .map(|candidate| candidate.source.compile())
            .collect::<Result<Vec<_>, _>>()?;
        if let Some(value) = &self.default
            && (field.is_list() || coerce(Cow::Borrowed(value), field.ty()).is_none())
        {
            return Err(invalid_argument("default", value));
        }
        let shared_list_op = list_op_of(&self.via, field)?;
        let own_steps = |candidate: &Candidate| {
            let list_op = list_op_of(&candidate.via, field)?;
            if list_op.is_some() && shared_list_op.is_some() {
                return Err(invalid_argument("split.index", ""));
            }
            let via = compile_ops(&candidate.via, limits)?;
            Ok(Steps { via, list_op })
        };
        let steps = own_steps(first)?;
        let other_steps = (others.iter())
            .map(|other| {
                (other.via != first.via)
                    .then(|| own_steps(other))
                    .transpose()
            })
            .collect::<Result<Vec<_>, _>>()?;
        let shared = Steps {
            via: compile_ops(&self.via, limits)?,
            list_op: shared_list_op,
        };
        let others = (others.into_iter().zip(templates).zip(other_steps))
            .map(|((candidate, template), steps)| CompiledCandidate {
                source: candidate.source,
                template,
                steps: steps.map(|steps| steps.then(shared.clone())),
            })
            .collect();
        Ok(CompiledRule {
            when,
            source: first.source.clone(),
            template,
            steps: steps.then(shared),
            others,
            declared: self,
        })
    }
}

/// One of the sources a rule tries in order, with its own ops (#331).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Candidate {
    source: Source,
    via: Vec<DeclaredOp>,
}

impl Candidate {
    /// Reads the source field `from`.
    pub fn new(from: impl Into<String>) -> Self {
        Self::with_source(Source::Field(from.into()))
    }

    /// Writes `template` as [`Rule::template`] does.
    pub fn template(template: impl Into<String>) -> Self {
        Self::with_source(Source::Template(template.into()))
    }

    fn with_source(source: Source) -> Self {
        Self {
            source,
            via: Vec::new(),
        }
    }

    /// Adds the ops of `ops` after those the candidate has.
    pub fn with_ops(mut self, ops: Ops) -> Self {
        self.via.extend(ops.into_declared());
        self
    }

    op_methods!();

    fn push(mut self, op: DeclaredOp) -> Self {
        self.via.push(op);
        self
    }
}

/// The position of the op that splits the text into the items of `field`.
fn list_op_of(via: &[DeclaredOp], field: &Field) -> Result<Option<usize>, SpecError> {
    let mut list_ops = (0..via.len()).filter(|&i| matches!(via[i], DeclaredOp::SplitAll(_)));
    let first = list_ops.next();
    if list_ops.next().is_some() || (first.is_some() && !field.is_list()) {
        return Err(invalid_argument("split.index", ""));
    }
    Ok(first)
}

fn compile_ops(via: &[DeclaredOp], limits: &RegexLimits) -> Result<Vec<CompiledOp>, SpecError> {
    via.iter().map(|op| op.compile(limits)).collect()
}

/// The ops of a source and the position of the one that splits its text into
/// the items of a list field.
#[derive(Debug, Clone)]
struct Steps {
    via: Vec<CompiledOp>,
    list_op: Option<usize>,
}

/// A source tried after the first one of a rule.
#[derive(Debug, Clone)]
struct CompiledCandidate {
    source: Source,
    template: Vec<TemplatePiece>,
    /// `None` when they are those of the first source.
    steps: Option<Steps>,
}

#[derive(Debug, Clone)]
pub(crate) struct CompiledRule {
    declared: Rule,
    when: Option<CompiledCondition>,
    source: Source,
    template: Vec<TemplatePiece>,
    steps: Steps,
    /// The sources after the first, with the fallback last.
    others: Vec<CompiledCandidate>,
}

impl PartialEq for CompiledRule {
    fn eq(&self, other: &Self) -> bool {
        self.declared == other.declared
    }
}

impl Eq for CompiledRule {}

impl CompiledRule {
    pub(crate) fn applies<'a, R: Recorder<'a>>(
        &'a self,
        position: usize,
        fields: Fields<'_, 'a>,
        context: &Context,
        recorder: &mut R,
        scratch: &mut MapScratch,
    ) -> bool {
        self.when
            .as_ref()
            .is_none_or(|when| when.holds(position, fields, context, recorder, scratch))
    }

    pub(crate) fn run<'a, R: Recorder<'a>>(
        &'a self,
        field: &'a Field,
        fields: Fields<'_, 'a>,
        context: &Context,
        mapped: &mut Mapped<'a>,
        recorder: &mut R,
        scratch: &mut MapScratch,
    ) {
        let list = field.is_list();
        let primary = (self.source).read(&self.template, fields, list, recorder);
        let mut outcome =
            primary.map(|got| (self.steps).convert_got(got, field, context, recorder, scratch));
        if !matches!(outcome, Some(Ok(_))) && !self.others.is_empty() {
            let other = self.read_others(field, fields, context, recorder, scratch);
            outcome = other.or(outcome);
        }
        if let (None, Some(default)) = (&outcome, &self.declared.default) {
            recorder.constant(default);
            let converted = coerce(Cow::Borrowed(default.as_str()), field.ty());
            recorder.coerced(converted.as_ref());
            outcome = converted.map(|value| Ok((value, Vec::new())));
        }
        match outcome {
            Some(Ok((value, failed_items))) => {
                for (index, by) in failed_items {
                    telemetry::emptied(field.name());
                    mapped.mark_emptied(format!("{}[{index}]", field.name()), by.name());
                }
                mapped.insert(field.name(), value);
            }
            Some(Err(by)) => {
                telemetry::emptied(field.name());
                mapped.mark_emptied(field.name(), by.name());
            }
            None => {}
        }
    }

    /// The outcome of the first source after the first that gives a value, or
    /// of the last one that reads a text.
    #[inline(never)]
    fn read_others<'a, R: Recorder<'a>>(
        &'a self,
        field: &Field,
        fields: Fields<'_, 'a>,
        context: &Context,
        recorder: &mut R,
        scratch: &mut MapScratch,
    ) -> Option<Outcome<'a, 'a>> {
        let mut outcome = None;
        for other in &self.others {
            let read = (other.source).read(&other.template, fields, field.is_list(), recorder);
            let Some(got) = read else { continue };
            let steps = other.steps.as_ref().unwrap_or(&self.steps);
            let converted = steps.convert_got(got, field, context, recorder, scratch);
            if converted.is_ok() {
                return Some(converted);
            }
            outcome = Some(converted);
        }
        outcome
    }

    /// The ops of the condition, then those of the sources.
    pub(crate) fn ops_mut(&mut self) -> impl Iterator<Item = &mut CompiledOp> {
        let when = self.when.iter_mut().flat_map(CompiledCondition::ops_mut);
        let others = (self.others.iter_mut()).filter_map(|other| other.steps.as_mut());
        when.chain(&mut self.steps.via)
            .chain(others.flat_map(|steps| &mut steps.via))
    }

    /// In the order of [`ops_mut`](Self::ops_mut).
    pub(crate) fn ops(&self) -> impl Iterator<Item = &CompiledOp> {
        let when = self.when.iter().flat_map(CompiledCondition::ops);
        let others = (self.others.iter()).filter_map(|other| other.steps.as_ref());
        when.chain(&self.steps.via)
            .chain(others.flat_map(|steps| &steps.via))
    }
}

/// What gave no value for a text.
#[derive(Clone, Copy)]
enum Cause<'o> {
    Op(&'o CompiledOp),
    Type,
    MaxItems,
}

impl<'o> Cause<'o> {
    /// The name [`EmptiedField::by`](moldette_core::EmptiedField::by) gives.
    fn name(self) -> &'o str {
        match self {
            Self::Op(op) => op.name(),
            Self::Type => "type",
            Self::MaxItems => "max_items",
        }
    }
}

/// The value of a text with the items left out of a list.
type Outcome<'o, 'a> = Result<(Value<'a>, Vec<(usize, Cause<'o>)>), Cause<'o>>;

impl Steps {
    /// These steps followed by those of the rule, of which at most one splits
    /// the text into items.
    fn then(mut self, shared: Self) -> Self {
        let own = self.via.len();
        self.list_op = self.list_op.or(shared.list_op.map(|i| own + i));
        self.via.extend(shared.via);
        self
    }

    // On the path of every rule, as `convert` and `convert_text`; see #157.
    #[inline(always)]
    fn convert_got<'a, R: Recorder<'a>>(
        &'a self,
        got: Got<'a, '_>,
        field: &Field,
        context: &Context,
        recorder: &mut R,
        scratch: &mut MapScratch,
    ) -> Outcome<'a, 'a> {
        match got {
            Got::Read(read) => self.convert(read, field, context, recorder, scratch),
            Got::Detached(text) => self.detached(text, field, context, scratch),
        }
    }

    fn detached<'o>(
        &'o self,
        text: &str,
        field: &Field,
        context: &Context,
        scratch: &mut MapScratch,
    ) -> Outcome<'o, 'static> {
        let read = Read::Text(Cow::Borrowed(text));
        let (value, failed) = self.convert(read, field, context, &mut Discard, scratch)?;
        Ok((value.into_owned(), failed))
    }

    #[inline(always)]
    fn convert<'o: 'a, 'a, R: Recorder<'a>>(
        &'o self,
        read: Read<'a>,
        field: &Field,
        context: &Context,
        recorder: &mut R,
        scratch: &mut MapScratch,
    ) -> Outcome<'o, 'a> {
        let Some(limit) = field.item_limit() else {
            let Read::Text(text) = read else {
                return Err(Cause::Type);
            };
            return convert_text(&self.via, text, field.ty(), context, recorder, scratch)
                .map(|value| (value, Vec::new()));
        };
        self.convert_list(read, limit, field.ty(), context, recorder, scratch)
    }

    #[inline(never)]
    fn convert_list<'o: 'a, 'a, R: Recorder<'a>>(
        &'o self,
        read: Read<'a>,
        limit: usize,
        ty: Type,
        context: &Context,
        recorder: &mut R,
        scratch: &mut MapScratch,
    ) -> Outcome<'o, 'a> {
        let (items, per_item) = match read {
            Read::Items(items) => (items, &self.via[..]),
            Read::Text(text) => {
                let (leading, list_op, per_item) = match self.list_op {
                    Some(i) => (&self.via[..i], self.via.get(i), &self.via[i + 1..]),
                    None => (&[][..], None, &self.via[..]),
                };
                let text =
                    apply_ops(leading, text, context, recorder, scratch).map_err(Cause::Op)?;
                (op::items(text, list_op), per_item)
            }
        };
        if items.len() > limit {
            return Err(Cause::MaxItems);
        }
        let mut values = Vec::with_capacity(items.len());
        let mut failed = Vec::new();
        for (index, item) in items.into_iter().enumerate() {
            recorder.element(index, &item);
            match convert_text(per_item, item, ty, context, recorder, scratch) {
                Ok(value) => values.push(value),
                Err(by) => failed.push((index, by)),
            }
        }
        Ok((Value::List(values), failed))
    }
}

#[inline(always)]
fn convert_text<'o: 'a, 'a, R: Recorder<'a>>(
    ops: &'o [CompiledOp],
    text: Cow<'a, str>,
    ty: Type,
    context: &Context,
    recorder: &mut R,
    scratch: &mut MapScratch,
) -> Result<Value<'a>, Cause<'o>> {
    let value = match (ops.split_last(), ty) {
        (Some((last @ CompiledOp::Timestamp(reader), leading)), Type::Timestamp) => {
            let text = apply_ops(leading, text, context, recorder, scratch).map_err(Cause::Op)?;
            let time = reader.read_rfc3339(&text, context.reference());
            recorder.step_time(last, time.as_ref());
            to_timestamp(time.ok_or(Cause::Op(last))?).map(Value::Timestamp)
        }
        _ => coerce(
            apply_ops(ops, text, context, recorder, scratch).map_err(Cause::Op)?,
            ty,
        ),
    };
    recorder.coerced(value.as_ref());
    value.ok_or(Cause::Type)
}
