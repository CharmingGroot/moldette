use regex_syntax::hir::Look;

use super::parse::{Node, Parsed, Repeat};
use crate::PatternErrorKind;

// The bytes that an instruction, a set and a range of a set count for. They
// are fixed so that every implementation accepts the same patterns.
const INST_SIZE: usize = 32;
const SET_SIZE: usize = 160;
const RANGE_SIZE: usize = 8;

#[derive(Debug, Clone)]
pub(super) enum Inst {
    Set(usize),
    Look(Look),
    /// Tries the first target, then the second.
    Split(usize, usize),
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
}

struct Compiler {
    program: Program,
    ranges: Vec<Vec<(char, char)>>,
    size: usize,
    limit: usize,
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
        },
        ranges: Vec::new(),
        size: 0,
        limit,
    };
    compiler.group(0, &parsed.node)?;
    compiler.push(Inst::End)?;
    Ok(compiler.program)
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
                self.node(node)?;
                self.push(Inst::End)?;
                let next = self.here();
                self.set(at, Inst::Atomic { next });
            }
            Node::Around {
                is_behind,
                is_negative,
                node,
            } => {
                let at = self.push(Inst::End)?;
                self.node(node)?;
                self.push(Inst::End)?;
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
            self.set(split, Inst::Split(split + 1, next));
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
            self.push(Inst::SetRun {
                set,
                min: *min,
                max: *max,
            })?;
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
        let split = |body, exit| {
            if *is_greedy {
                Inst::Split(body, exit)
            } else {
                Inst::Split(exit, body)
            }
        };
        let Some(max) = max else {
            let register = self.register();
            let skip = match min {
                0 => Some(self.push(Inst::End)?),
                _ => None,
            };
            let start = self.push(Inst::Save(register))?;
            self.node(node)?;
            let end = self.push(Inst::End)?;
            let again = self.push(Inst::End)?;
            let exit = self.here();
            self.set(end, Inst::LoopEnd { register, exit });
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
