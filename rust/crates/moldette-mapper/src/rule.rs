use std::borrow::Cow;

use moldette_core::{Context, Field, Mapped, RegexLimits, SpecError, TemplatePiece, Type, Value};

use crate::coerce::{coerce, to_timestamp};
use crate::condition::{CompiledCondition, Condition};
use crate::op::{self, CompiledOp, DeclaredOp, MapScratch, invalid_argument};
use crate::ops::{Ops, apply_ops};
use crate::recorder::{Discard, Recorder};
use crate::source::{Fields, Got, Read, Source, read_field};
use crate::telemetry;

/// Where one output field takes its value from, and the ops applied to it.
///
/// Ops run on the text of the source in the order they are added, before the
/// text is converted to the field's schema type. An op that cannot handle its
/// input leaves the value absent (#5).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Rule {
    pub(crate) target: String,
    source: Source,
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

    fn with_source(target: impl Into<String>, source: Source) -> Self {
        Self {
            target: target.into(),
            source,
            fallback: None,
            via: Vec::new(),
            default: None,
            when: None,
        }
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
        let template = self.source.compile()?;
        if let Some(value) = &self.default
            && (field.is_list() || coerce(Cow::Borrowed(value), field.ty()).is_none())
        {
            return Err(invalid_argument("default", value));
        }
        let list_ops: Vec<usize> = (0..self.via.len())
            .filter(|&i| matches!(self.via[i], DeclaredOp::SplitAll(_)))
            .collect();
        if list_ops.len() > usize::from(field.is_list()) {
            return Err(invalid_argument("split.index", ""));
        }
        let via = self
            .via
            .iter()
            .map(|op| op.compile(limits))
            .collect::<Result<_, _>>()?;
        Ok(CompiledRule {
            declared: self,
            when,
            template,
            via,
            list_op: list_ops.first().copied(),
        })
    }
}

#[derive(Debug, Clone)]
pub(crate) struct CompiledRule {
    declared: Rule,
    when: Option<CompiledCondition>,
    template: Vec<TemplatePiece>,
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
        let primary = (self.declared.source).read(&self.template, fields, list, recorder);
        let mut found = primary.is_some();
        let mut value =
            primary.and_then(|got| self.convert_got(got, field, context, recorder, scratch));
        if value.is_none() {
            let fallback = self
                .declared
                .fallback
                .as_deref()
                .and_then(|name| read_field(name, fields, list, recorder));
            found |= fallback.is_some();
            value =
                fallback.and_then(|got| self.convert_got(got, field, context, recorder, scratch));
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

    /// The ops of the condition, then those of the rule.
    pub(crate) fn ops_mut(&mut self) -> impl Iterator<Item = &mut CompiledOp> {
        let when = self.when.iter_mut().flat_map(CompiledCondition::ops_mut);
        when.chain(&mut self.via)
    }

    /// In the order of [`ops_mut`](Self::ops_mut).
    pub(crate) fn ops(&self) -> impl Iterator<Item = &CompiledOp> {
        let when = self.when.iter().flat_map(CompiledCondition::ops);
        when.chain(&self.via)
    }

    fn convert_got<'a, R: Recorder<'a>>(
        &'a self,
        got: Got<'a, '_>,
        field: &Field,
        context: &Context,
        recorder: &mut R,
        scratch: &mut MapScratch,
    ) -> Option<(Value<'a>, Vec<usize>)> {
        match got {
            Got::Read(read) => self.convert(read, field, context, recorder, scratch),
            Got::Detached(text) => self.detached(text, field, context, scratch),
        }
    }

    fn detached(
        &self,
        text: &str,
        field: &Field,
        context: &Context,
        scratch: &mut MapScratch,
    ) -> Option<(Value<'static>, Vec<usize>)> {
        let read = Read::Text(Cow::Borrowed(text));
        let (value, failed) = self.convert(read, field, context, &mut Discard, scratch)?;
        Some((value.into_owned(), failed))
    }

    fn convert<'a, R: Recorder<'a>>(
        &'a self,
        read: Read<'a>,
        field: &Field,
        context: &Context,
        recorder: &mut R,
        scratch: &mut MapScratch,
    ) -> Option<(Value<'a>, Vec<usize>)> {
        let Some(limit) = field.item_limit() else {
            let Read::Text(text) = read else {
                return None;
            };
            return convert_text(&self.via, text, field.ty(), context, recorder, scratch)
                .map(|value| (value, Vec::new()));
        };
        let (items, per_item) = match read {
            Read::Items(items) => (items, &self.via[..]),
            Read::Text(text) => {
                let (leading, list_op, per_item) = match self.list_op {
                    Some(i) => (&self.via[..i], self.via.get(i), &self.via[i + 1..]),
                    None => (&[][..], None, &self.via[..]),
                };
                let text = apply_ops(leading, text, context, recorder, scratch)?;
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
    ops: &'a [CompiledOp],
    text: Cow<'a, str>,
    ty: Type,
    context: &Context,
    recorder: &mut R,
    scratch: &mut MapScratch,
) -> Option<Value<'a>> {
    let value = match (ops.split_last(), ty) {
        (Some((last @ CompiledOp::Timestamp(reader), leading)), Type::Timestamp) => {
            let text = apply_ops(leading, text, context, recorder, scratch)?;
            let time = reader.read_rfc3339(&text, context.reference());
            recorder.step_time(last, time.as_ref());
            to_timestamp(time?).map(Value::Timestamp)
        }
        _ => coerce(apply_ops(ops, text, context, recorder, scratch)?, ty),
    };
    recorder.coerced(value.as_ref());
    value
}
