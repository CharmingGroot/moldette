use std::borrow::Cow;

use moldette_core::Context;

use crate::op::{CompiledOp, DeclaredOp, MapScratch};
use crate::recorder::Recorder;

/// Ops applied in order to a text, with the methods of [`Rule`](crate::Rule)
/// that add one. They are given to a rule with
/// [`Rule::with_ops`](crate::Rule::with_ops), to a candidate with
/// [`Candidate::with_ops`](crate::Candidate::with_ops) or to a condition with
/// [`Condition::with_ops`](crate::Condition::with_ops) (#318, #331).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Ops(Vec<DeclaredOp>);

impl Ops {
    pub fn new() -> Self {
        Self::default()
    }

    pub(crate) fn into_declared(self) -> Vec<DeclaredOp> {
        self.0
    }

    op_methods!();

    fn push(mut self, op: DeclaredOp) -> Self {
        self.0.push(op);
        self
    }
}

/// The text after `ops`, or the op that gives none.
pub(crate) fn apply_ops<'o: 'a, 'a, R: Recorder<'a>>(
    ops: &'o [CompiledOp],
    text: Cow<'a, str>,
    context: &Context,
    recorder: &mut R,
    scratch: &mut MapScratch,
) -> Result<Cow<'a, str>, &'o CompiledOp> {
    ops.iter().try_fold(text, |text, op| {
        let output = op.apply(text, context, scratch);
        recorder.step(op, output.as_ref());
        output.ok_or(op)
    })
}
