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
        if self.candidates.is_empty() {
            return Err(invalid_argument("candidates", ""));
        }
        let fallback = self.fallback.clone().map(Candidate::new);
        let candidates: Vec<_> = self.candidates.iter().cloned().chain(fallback).collect();
        let templates = (candidates.iter())
            .map(|candidate| candidate.source.compile())
            .collect::<Result<Vec<_>, _>>()?;
        if let Some(value) = &self.default
            && (field.is_list() || coerce(Cow::Borrowed(value), field.ty()).is_none())
        {
            return Err(invalid_argument("default", value));
        }
        let list_op = list_op_of(&self.via, field)?;
        let sources = (candidates.into_iter().zip(templates))
            .map(|(candidate, template)| {
                let own_list_op = list_op_of(&candidate.via, field)?;
                if own_list_op.is_some() && list_op.is_some() {
                    return Err(invalid_argument("split.index", ""));
                }
                Ok(CompiledCandidate {
                    source: candidate.source,
                    template,
                    via: compile_ops(&candidate.via, limits)?,
                    list_op: own_list_op,
                })
            })
            .collect::<Result<_, _>>()?;
        let via = compile_ops(&self.via, limits)?;
        Ok(CompiledRule {
            declared: self,
            when,
            candidates: sources,
            via,
            list_op,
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

#[derive(Debug, Clone)]
struct CompiledCandidate {
    source: Source,
    template: Vec<TemplatePiece>,
    via: Vec<CompiledOp>,
    list_op: Option<usize>,
}

/// The ops of a candidate, then those of its rule.
#[derive(Clone, Copy)]
struct Chain<'a> {
    own: &'a [CompiledOp],
    shared: &'a [CompiledOp],
}

impl<'a> Chain<'a> {
    fn apply<R: Recorder<'a>>(
        self,
        text: Cow<'a, str>,
        context: &Context,
        recorder: &mut R,
        scratch: &mut MapScratch,
    ) -> Option<Cow<'a, str>> {
        let text = apply_ops(self.own, text, context, recorder, scratch)?;
        apply_ops(self.shared, text, context, recorder, scratch)
    }

    /// The ops before the one that splits the text into items, that op, and
    /// the ops of each item. `own` and `shared` are its position.
    fn around(
        self,
        own: Option<usize>,
        shared: Option<usize>,
    ) -> (Self, Option<&'a CompiledOp>, Self) {
        let none = &self.own[..0];
        let (leading, op, per_item) = match (own, shared) {
            (Some(i), _) => (
                (&self.own[..i], none),
                self.own.get(i),
                (&self.own[i + 1..], self.shared),
            ),
            (None, Some(i)) => (
                (self.own, &self.shared[..i]),
                self.shared.get(i),
                (none, &self.shared[i + 1..]),
            ),
            (None, None) => ((none, none), None, (self.own, self.shared)),
        };
        let chain = |(own, shared)| Self { own, shared };
        (chain(leading), op, chain(per_item))
    }

    /// The last op with those before it.
    fn split_last(self) -> Option<(&'a CompiledOp, Self)> {
        let (last, own, shared) = match (self.shared.split_last(), self.own.split_last()) {
            (Some((last, shared)), _) => (last, self.own, shared),
            (None, Some((last, own))) => (last, own, self.shared),
            (None, None) => return None,
        };
        Some((last, Self { own, shared }))
    }
}

#[derive(Debug, Clone)]
pub(crate) struct CompiledRule {
    declared: Rule,
    when: Option<CompiledCondition>,
    /// The sources in the order they are tried, with the fallback last.
    candidates: Vec<CompiledCandidate>,
    via: Vec<CompiledOp>,
    list_op: Option<usize>,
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
        let mut found = false;
        let mut value = None;
        for candidate in &self.candidates {
            let read = (candidate.source).read(&candidate.template, fields, list, recorder);
            found |= read.is_some();
            value = read.and_then(|got| {
                self.convert_got(candidate, got, field, context, recorder, scratch)
            });
            if value.is_some() {
                break;
            }
        }
        if let (false, Some(default)) = (found, &self.declared.default) {
            recorder.constant(default);
            let converted = coerce(Cow::Borrowed(default.as_str()), field.ty());
            recorder.coerced(converted.as_ref());
            value = converted.map(|value| (value, Vec::new()));
        }
        match value {
            Some((value, failed_items)) => {
                for index in failed_items {
                    telemetry::emptied(field.name());
                    mapped.mark_emptied(format!("{}[{index}]", field.name()));
                }
                mapped.insert(field.name(), value);
            }
            None if found => {
                telemetry::emptied(field.name());
                mapped.mark_emptied(field.name());
            }
            None => {}
        }
    }

    /// The ops of the condition, then those of the candidates and the rule.
    pub(crate) fn ops_mut(&mut self) -> impl Iterator<Item = &mut CompiledOp> {
        let when = self.when.iter_mut().flat_map(CompiledCondition::ops_mut);
        let own = (self.candidates.iter_mut()).flat_map(|candidate| &mut candidate.via);
        when.chain(own).chain(&mut self.via)
    }

    /// In the order of [`ops_mut`](Self::ops_mut).
    pub(crate) fn ops(&self) -> impl Iterator<Item = &CompiledOp> {
        let when = self.when.iter().flat_map(CompiledCondition::ops);
        let own = (self.candidates.iter()).flat_map(|candidate| &candidate.via);
        when.chain(own).chain(&self.via)
    }

    fn convert_got<'a, R: Recorder<'a>>(
        &'a self,
        candidate: &'a CompiledCandidate,
        got: Got<'a, '_>,
        field: &Field,
        context: &Context,
        recorder: &mut R,
        scratch: &mut MapScratch,
    ) -> Option<(Value<'a>, Vec<usize>)> {
        match got {
            Got::Read(read) => self.convert(candidate, read, field, context, recorder, scratch),
            Got::Detached(text) => self.detached(candidate, text, field, context, scratch),
        }
    }

    fn detached(
        &self,
        candidate: &CompiledCandidate,
        text: &str,
        field: &Field,
        context: &Context,
        scratch: &mut MapScratch,
    ) -> Option<(Value<'static>, Vec<usize>)> {
        let read = Read::Text(Cow::Borrowed(text));
        let (value, failed) =
            self.convert(candidate, read, field, context, &mut Discard, scratch)?;
        Some((value.into_owned(), failed))
    }

    fn convert<'a, R: Recorder<'a>>(
        &'a self,
        candidate: &'a CompiledCandidate,
        read: Read<'a>,
        field: &Field,
        context: &Context,
        recorder: &mut R,
        scratch: &mut MapScratch,
    ) -> Option<(Value<'a>, Vec<usize>)> {
        let chain = Chain {
            own: &candidate.via,
            shared: &self.via,
        };
        let Some(limit) = field.item_limit() else {
            let Read::Text(text) = read else {
                return None;
            };
            return convert_text(chain, text, field.ty(), context, recorder, scratch)
                .map(|value| (value, Vec::new()));
        };
        let (items, per_item) = match read {
            Read::Items(items) => (items, chain),
            Read::Text(text) => {
                let (leading, list_op, per_item) = chain.around(candidate.list_op, self.list_op);
                let text = leading.apply(text, context, recorder, scratch)?;
                (op::items(text, list_op), per_item)
            }
        };
        if items.len() > limit {
            return None;
        }
        let mut values = Vec::with_capacity(items.len());
        let mut failed = Vec::new();
        for (index, item) in items.into_iter().enumerate() {
            recorder.element(index, &item);
            match convert_text(per_item, item, field.ty(), context, recorder, scratch) {
                Some(value) => values.push(value),
                None => failed.push(index),
            }
        }
        Some((Value::List(values), failed))
    }
}

fn convert_text<'a, R: Recorder<'a>>(
    ops: Chain<'a>,
    text: Cow<'a, str>,
    ty: Type,
    context: &Context,
    recorder: &mut R,
    scratch: &mut MapScratch,
) -> Option<Value<'a>> {
    let value = match (ops.split_last(), ty) {
        (Some((last @ CompiledOp::Timestamp(reader), leading)), Type::Timestamp) => {
            let text = leading.apply(text, context, recorder, scratch)?;
            let time = reader.read_rfc3339(&text, context.reference());
            recorder.step_time(last, time.as_ref());
            to_timestamp(time?).map(Value::Timestamp)
        }
        _ => coerce(ops.apply(text, context, recorder, scratch)?, ty),
    };
    recorder.coerced(value.as_ref());
    value
}
