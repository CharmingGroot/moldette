use regex_syntax::hir::{ClassUnicode, ClassUnicodeRange, Look};

use super::parse::{Node, Parsed, Repeat};
use crate::PatternErrorKind;

// The bytes that an instruction, a set and a range of a set count for. They
// are fixed so that every implementation accepts the same patterns.
const INST_SIZE: usize = 32;
const SET_SIZE: usize = 160;
const RANGE_SIZE: usize = 8;

/// What a search may remember about an instruction, as the way it goes on from
/// a position has to depend on the position alone.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum MemoUse {
    /// Nothing: the pattern has a backreference, the instruction is in a
    /// look-behind, which has to end at one position, or it is in an
    /// iteration that may be empty, whose end depends on where it started.
    Never,
    /// Where it fails. The groups it sets are not remembered.
    Failure,
    /// Where it fails and where its lookaround or atomic group ends, as
    /// neither has a group whose text is kept.
    Outcome,
}

#[derive(Debug, Clone)]
pub(super) enum Inst {
    Set(usize),
    Look(Look),
    /// Tries the first target, then the second.
    Split {
        first: usize,
        second: usize,
        memo: MemoUse,
    },
    Jump(usize),
    Save(usize),
    /// Closes a group that started at the position in `register`, so that a
    /// reference inside the group still sees what the group matched before.
    Close {
        group: usize,
        register: usize,
    },
    /// As many characters of the set as there are, then one fewer at a time.
    SetRun {
        set: usize,
        min: u32,
        max: Option<u32>,
        memo: MemoUse,
    },
    /// Leaves the loop when the iteration that started at the position in
    /// `register` matched the empty text, as Perl and Java do.
    LoopEnd {
        register: usize,
        exit: usize,
    },
    /// Runs the instructions after this one up to their `End` without a way
    /// back into them, and continues at `next`.
    Atomic {
        next: usize,
    },
    Around {
        /// The widths of the text that a look-behind can match, in
        /// characters.
        behind: Option<(u32, Option<u32>)>,
        is_negative: bool,
        next: usize,
    },
    Backreference {
        group: usize,
        ignores_case: bool,
    },
    End,
}

#[derive(Debug, Clone)]
pub(super) struct Set {
    ascii: [bool; 128],
    ranges: Box<[(char, char)]>,
}

impl Set {
    fn new(ranges: &[(char, char)]) -> Self {
        let mut ascii = [false; 128];
        for (byte, slot) in (0u8..).zip(&mut ascii) {
            *slot = in_ranges(ranges, char::from(byte));
        }
        Self {
            ascii,
            ranges: ranges.into(),
        }
    }

    pub(super) fn contains(&self, c: char) -> bool {
        match self.ascii.get(c as usize) {
            Some(contains) => *contains,
            None => in_ranges(&self.ranges, c),
        }
    }
}

pub(super) fn in_ranges(ranges: &[(char, char)], c: char) -> bool {
    ranges
        .binary_search_by(|&(start, end)| {
            if end < c {
                std::cmp::Ordering::Less
            } else if start > c {
                std::cmp::Ordering::Greater
            } else {
                std::cmp::Ordering::Equal
            }
        })
        .is_ok()
}

#[derive(Debug)]
pub(super) struct Program {
    pub(super) insts: Vec<Inst>,
    pub(super) sets: Vec<Set>,
    pub(super) slots: usize,
    /// Whether a match can only start at the start of the text.
    pub(super) is_anchored: bool,
    /// The characters that a match starts with, unless it can start with any
    /// or be empty.
    pub(super) first: Option<Set>,
}

struct Compiler {
    program: Program,
    ranges: Vec<Vec<(char, char)>>,
    size: usize,
    limit: usize,
    memo: MemoUse,
    remembers: bool,
}

type Result<T> = std::result::Result<T, PatternErrorKind>;

/// Compiles `parsed` into at most `limit` bytes.
pub(super) fn compile(parsed: &Parsed, limit: usize) -> Result<Program> {
    let mut compiler = Compiler {
        program: Program {
            insts: Vec::new(),
            sets: Vec::new(),
            slots: parsed.names.len() * 2,
            is_anchored: is_anchored(&parsed.node),
            first: match first(&parsed.node) {
                (false, Some(ranges)) => Some(Set::new(&ranges)),
                _ => None,
            },
        },
        ranges: Vec::new(),
        size: 0,
        limit,
        memo: MemoUse::Never,
        remembers: !has(&parsed.node, &|node| {
            matches!(node, Node::Backreference { .. })
        }),
    };
    if compiler.remembers {
        compiler.memo = MemoUse::Failure;
    }
    compiler.group(0, &parsed.node)?;
    compiler.push(Inst::End)?;
    Ok(compiler.program)
}

/// Whether `node` can match without a character, and the characters that a
/// match with one starts with, `None` being any.
fn first(node: &Node) -> (bool, Option<Vec<(char, char)>>) {
    let join = |left: Option<Vec<_>>, right: Option<Vec<_>>| {
        left.zip(right).map(|(left, right)| {
            let ranges = left.into_iter().chain(right);
            let ranges = ranges.map(|(start, end)| ClassUnicodeRange::new(start, end));
            let class = ClassUnicode::new(ranges);
            class.iter().map(|r| (r.start(), r.end())).collect()
        })
    };
    match node {
        Node::Empty | Node::Look(_) | Node::Around { .. } => (true, Some(Vec::new())),
        Node::Backreference { .. } => (true, None),
        Node::Set(ranges) => (false, Some(ranges.clone())),
        Node::Group(_, node) | Node::Atomic(node) => first(node),
        Node::Repeat(repeat) => {
            let (is_empty, ranges) = first(&repeat.node);
            (is_empty || repeat.min == 0, ranges)
        }
        Node::Concat(nodes) => {
            let mut all = Some(Vec::new());
            for node in nodes {
                let (is_empty, ranges) = first(node);
                all = join(all, ranges);
                if !is_empty {
                    return (false, all);
                }
            }
            (true, all)
        }
        Node::Alternation(nodes) => nodes.iter().map(first).fold(
            (false, Some(Vec::new())),
            |(all_empty, all), (is_empty, ranges)| (all_empty || is_empty, join(all, ranges)),
        ),
    }
}

fn is_anchored(node: &Node) -> bool {
    match node {
        Node::Look(look) => *look == Look::Start,
        Node::Concat(nodes) => nodes.first().is_some_and(is_anchored),
        Node::Alternation(nodes) => nodes.iter().all(is_anchored),
        Node::Group(_, node) | Node::Atomic(node) => is_anchored(node),
        _ => false,
    }
}

/// Whether `node` or a node inside it is one that `is_wanted` accepts.
fn has(node: &Node, is_wanted: &impl Fn(&Node) -> bool) -> bool {
    is_wanted(node)
        || match node {
            Node::Concat(nodes) | Node::Alternation(nodes) => {
                nodes.iter().any(|node| has(node, is_wanted))
            }
            Node::Group(_, node)
            | Node::Atomic(node)
            | Node::Repeat(Repeat { node, .. })
            | Node::Around { node, .. } => has(node, is_wanted),
            _ => false,
        }
}

/// The least and the most characters that `node` can match, the most being
/// `None` when there is no bound.
fn widths(node: &Node) -> (u32, Option<u32>) {
    match node {
        Node::Empty | Node::Look(_) | Node::Around { .. } => (0, Some(0)),
        Node::Set(_) => (1, Some(1)),
        Node::Backreference { .. } => (0, None),
        Node::Group(_, node) | Node::Atomic(node) => widths(node),
        Node::Concat(nodes) => {
            nodes
                .iter()
                .map(widths)
                .fold((0, Some(0)), |(least, most), (min, max)| {
                    let most = most.zip(max).and_then(|(most, max)| most.checked_add(max));
                    (least.saturating_add(min), most)
                })
        }
        Node::Alternation(nodes) => {
            let widths = nodes.iter().map(widths);
            widths
                .reduce(|(least, most), (min, max)| {
                    (
                        least.min(min),
                        most.zip(max).map(|(most, max)| most.max(max)),
                    )
                })
                .unwrap_or((0, Some(0)))
        }
        Node::Repeat(repeat) => {
            let (min, max) = widths(&repeat.node);
            let most = match (max, repeat.max) {
                (Some(0), _) => Some(0),
                (Some(max), Some(times)) => max.checked_mul(times),
                _ => None,
            };
            (min.saturating_mul(repeat.min), most)
        }
    }
}

/// Whether `node` has a match of the empty text in some text. A reference
/// has one when its group has, or when it is inside its own group.
pub(super) fn matches_empty(node: &Node, root: &Node) -> bool {
    fn group(node: &Node, index: usize) -> Option<&Node> {
        match node {
            Node::Group(found, inner) if *found == index => Some(inner),
            Node::Concat(nodes) | Node::Alternation(nodes) => {
                nodes.iter().find_map(|node| group(node, index))
            }
            Node::Group(_, node)
            | Node::Atomic(node)
            | Node::Repeat(Repeat { node, .. })
            | Node::Around { node, .. } => group(node, index),
            _ => None,
        }
    }
    fn visit(node: &Node, root: &Node, open: &mut Vec<usize>) -> bool {
        match node {
            Node::Empty | Node::Look(_) | Node::Around { .. } => true,
            Node::Set(_) => false,
            Node::Concat(nodes) => nodes.iter().all(|node| visit(node, root, open)),
            Node::Alternation(nodes) => nodes.iter().any(|node| visit(node, root, open)),
            Node::Group(index, node) => {
                open.push(*index);
                let is_empty = visit(node, root, open);
                open.pop();
                is_empty
            }
            Node::Atomic(node) => visit(node, root, open),
            Node::Repeat(repeat) => repeat.min == 0 || visit(&repeat.node, root, open),
            Node::Backreference { group: index, .. } => {
                if open.contains(index) {
                    return true;
                }
                open.push(*index);
                let is_empty = group(root, *index).is_none_or(|node| visit(node, root, open));
                open.pop();
                is_empty
            }
        }
    }
    visit(node, root, &mut Vec::new())
}

impl Compiler {
    fn push(&mut self, inst: Inst) -> Result<usize> {
        self.grow(INST_SIZE)?;
        self.program.insts.push(inst);
        Ok(self.program.insts.len() - 1)
    }

    fn grow(&mut self, bytes: usize) -> Result<()> {
        self.size += bytes;
        if self.size > self.limit {
            return Err(PatternErrorKind::Limit);
        }
        Ok(())
    }

    fn register(&mut self) -> usize {
        self.program.slots += 1;
        self.program.slots - 1
    }

    fn here(&self) -> usize {
        self.program.insts.len()
    }

    fn set(&mut self, at: usize, inst: Inst) {
        if let Some(slot) = self.program.insts.get_mut(at) {
            *slot = inst;
        }
    }

    fn set_index(&mut self, ranges: &[(char, char)]) -> Result<usize> {
        if let Some(index) = self.ranges.iter().position(|known| known == ranges) {
            return Ok(index);
        }
        self.grow(SET_SIZE + ranges.len() * RANGE_SIZE)?;
        self.ranges.push(ranges.to_vec());
        self.program.sets.push(Set::new(ranges));
        Ok(self.ranges.len() - 1)
    }

    fn group(&mut self, group: usize, node: &Node) -> Result<()> {
        let register = self.register();
        self.push(Inst::Save(register))?;
        self.node(node)?;
        self.push(Inst::Close { group, register })?;
        Ok(())
    }

    fn node(&mut self, node: &Node) -> Result<()> {
        match node {
            Node::Empty => {}
            Node::Set(ranges) => {
                let set = self.set_index(ranges)?;
                self.push(Inst::Set(set))?;
            }
            Node::Look(look) => {
                self.push(Inst::Look(*look))?;
            }
            Node::Concat(nodes) => {
                for node in nodes {
                    self.node(node)?;
                }
            }
            Node::Alternation(nodes) => self.alternation(nodes)?,
            Node::Group(group, node) => self.group(*group, node)?,
            Node::Atomic(node) => {
                let at = self.push(Inst::End)?;
                self.nested(node, false, false)?;
                let next = self.here();
                self.set(at, Inst::Atomic { next });
            }
            Node::Around {
                is_behind,
                is_negative,
                node,
            } => {
                let at = self.push(Inst::End)?;
                self.nested(node, *is_behind, *is_negative)?;
                let around = Inst::Around {
                    behind: is_behind.then(|| widths(node)),
                    is_negative: *is_negative,
                    next: self.here(),
                };
                self.set(at, around);
            }
            Node::Backreference {
                group,
                ignores_case,
            } => {
                self.push(Inst::Backreference {
                    group: *group,
                    ignores_case: *ignores_case,
                })?;
            }
            Node::Repeat(repeat) => self.repeat(repeat)?,
        }
        Ok(())
    }

    /// Compiles `node` as a program of its own, which ends with an `End`.
    fn nested(&mut self, node: &Node, is_behind: bool, is_negative: bool) -> Result<()> {
        let memo = if !self.remembers || is_behind {
            MemoUse::Never
        } else if is_negative || !has(node, &|node| matches!(node, Node::Group(..))) {
            MemoUse::Outcome
        } else {
            MemoUse::Failure
        };
        let outer = std::mem::replace(&mut self.memo, memo);
        self.node(node)?;
        self.memo = outer;
        self.push(Inst::End)?;
        Ok(())
    }

    fn alternation(&mut self, nodes: &[Node]) -> Result<()> {
        let mut jumps = Vec::new();
        for (i, node) in nodes.iter().enumerate() {
            if i + 1 == nodes.len() {
                self.node(node)?;
                break;
            }
            let split = self.push(Inst::End)?;
            self.node(node)?;
            jumps.push(self.push(Inst::End)?);
            let next = self.here();
            let (first, second, memo) = (split + 1, next, self.memo);
            self.set(
                split,
                Inst::Split {
                    first,
                    second,
                    memo,
                },
            );
        }
        let end = self.here();
        for jump in jumps {
            self.set(jump, Inst::Jump(end));
        }
        Ok(())
    }

    fn repeat(&mut self, repeat: &Repeat) -> Result<()> {
        let Repeat {
            min,
            max,
            is_greedy,
            node,
        } = repeat;
        if let (Node::Set(ranges), true) = (node.as_ref(), *is_greedy) {
            let set = self.set_index(ranges)?;
            let (mut min, max, memo) = (*min, *max, self.memo);
            let run = |min, max, memo| Inst::SetRun {
                set,
                min,
                max,
                memo,
            };
            if max.is_none() && min > 0 {
                self.push(match min {
                    1 => Inst::Set(set),
                    _ => run(min, Some(min), MemoUse::Never),
                })?;
                min = 0;
            }
            let memo = if max.is_none() { memo } else { MemoUse::Never };
            self.push(run(min, max, memo))?;
            return Ok(());
        }
        let copies = match max {
            Some(_) => *min,
            None => min.saturating_sub(1),
        };
        for _ in 0..copies {
            let start = self.here();
            self.node(node)?;
            if self.here() == start {
                break;
            }
        }
        let memo = self.memo;
        let split = |body, exit| {
            let (first, second) = if *is_greedy {
                (body, exit)
            } else {
                (exit, body)
            };
            Inst::Split {
                first,
                second,
                memo,
            }
        };
        let Some(max) = max else {
            let skip = match min {
                0 => Some(self.push(Inst::End)?),
                _ => None,
            };
            let start = self.here();
            let check = if matches_empty(node, node) {
                let register = self.register();
                self.push(Inst::Save(register))?;
                self.memo = MemoUse::Never;
                self.node(node)?;
                self.memo = memo;
                Some((self.push(Inst::End)?, register))
            } else {
                self.node(node)?;
                None
            };
            let again = self.push(Inst::End)?;
            let exit = self.here();
            if let Some((end, register)) = check {
                self.set(end, Inst::LoopEnd { register, exit });
            }
            for at in skip.into_iter().chain([again]) {
                self.set(at, split(start, exit));
            }
            return Ok(());
        };
        let mut splits = Vec::new();
        for _ in *min..*max {
            splits.push(self.push(Inst::End)?);
            self.node(node)?;
        }
        let exit = self.here();
        for at in splits {
            self.set(at, split(at + 1, exit));
        }
        Ok(())
    }
}
