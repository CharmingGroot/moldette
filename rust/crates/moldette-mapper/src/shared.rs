use std::borrow::Cow;
use std::collections::HashMap;

use crate::kept::Point;
use crate::op::DeclaredOp;
use crate::source::Source;

/// A source with its ops and the points that [`share_ops`] gives it.
pub(crate) struct Site<'s> {
    source: Cow<'s, Source>,
    ops: Vec<&'s DeclaredOp>,
    points: &'s mut Vec<Point>,
}

impl<'s> Site<'s> {
    /// The leading ops of `ops` up to a `split_all` or a custom op may be
    /// shared. A custom op runs as often as without sharing.
    pub(crate) fn new(
        source: Cow<'s, Source>,
        ops: impl IntoIterator<Item = &'s DeclaredOp>,
        points: &'s mut Vec<Point>,
    ) -> Self {
        let shareable =
            |op: &&DeclaredOp| !matches!(op, DeclaredOp::SplitAll(_) | DeclaredOp::Custom(_));
        Self {
            source,
            ops: ops.into_iter().take_while(shareable).collect(),
            points,
        }
    }
}

/// Gives each of `sites` a point after the leading ops that another one has on
/// the same source, where the two part or one ends. Returns how many texts
/// they keep for a record.
///
/// Leading ops that only take a part of the text are not shared on their own,
/// as keeping the text takes as long as they do.
pub(crate) fn share_ops(sites: Vec<Site<'_>>) -> usize {
    let (keys, points): (Vec<_>, Vec<_>) = sites
        .into_iter()
        .map(|site| ((site.source, site.ops), site.points))
        .unzip();
    let mut users: HashMap<(&Source, &[&DeclaredOp]), usize> = HashMap::new();
    for (source, ops) in &keys {
        for length in 1..=ops.len() {
            if let Some(leading) = ops.get(..length) {
                *users.entry((source.as_ref(), leading)).or_default() += 1;
            }
        }
    }
    let mut slots = HashMap::new();
    for ((source, ops), points) in keys.iter().zip(points) {
        let users_of = |length: usize| {
            let leading = ops.get(..length)?;
            users.get(&(source.as_ref(), leading)).copied()
        };
        for length in 1..=ops.len() {
            let Some(leading) = ops.get(..length) else {
                continue;
            };
            let here = users_of(length).unwrap_or(0);
            let all_go_on = users_of(length + 1) == Some(here);
            if here < 2 || all_go_on || leading.iter().all(|op| op.takes_a_part()) {
                continue;
            }
            let next = slots.len();
            let slot = *slots.entry((source.as_ref(), leading)).or_insert(next);
            points.push(Point::new(length, slot));
        }
    }
    slots.len()
}
