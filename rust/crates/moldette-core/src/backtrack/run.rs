use std::sync::LazyLock;

use regex_syntax::hir::{Class, ClassUnicode, ClassUnicodeRange, HirKind, Look};

use super::StepLimitError;
use super::program::{Inst, Program, in_ranges};

static WORD: LazyLock<Vec<(char, char)>> = LazyLock::new(|| {
    let parsed = regex_syntax::parse(r"\w");
    match parsed.as_ref().map(|hir| hir.kind()) {
        Ok(HirKind::Class(Class::Unicode(class))) => {
            class.iter().map(|r| (r.start(), r.end())).collect()
        }
        _ => Vec::new(),
    }
});

enum Undo {
    Branch {
        pc: usize,
        at: usize,
    },
    Slot {
        slot: usize,
        old: Option<usize>,
    },
    /// A run of characters that can give one back while it ends after `min`.
    Run {
        pc: usize,
        min: usize,
        at: usize,
    },
}

struct Search<'s> {
    program: &'s Program,
    text: &'s str,
    slots: &'s mut Vec<Option<usize>>,
    undo: Vec<Undo>,
    steps: &'s mut u64,
}

pub(super) fn search(
    program: &Program,
    groups: usize,
    text: &str,
    start: usize,
    steps: &mut u64,
    slots: &mut Vec<Option<usize>>,
) -> Result<bool, StepLimitError> {
    slots.clear();
    slots.resize(program.slots, None);
    let mut search = Search {
        program,
        text,
        slots,
        undo: Vec::new(),
        steps,
    };
    let mut at = start;
    let found = loop {
        if search.run(0, at, None)?.is_some() {
            break true;
        }
        let next = search.char_at(at).map(|c| at + c.len_utf8());
        match next {
            Some(next) if !program.is_anchored => at = next,
            _ => break false,
        }
    };
    slots.truncate(groups * 2);
    Ok(found)
}

impl Search<'_> {
    fn step(&mut self) -> Result<(), StepLimitError> {
        *self.steps = self.steps.checked_sub(1).ok_or(StepLimitError)?;
        Ok(())
    }

    fn char_at(&self, at: usize) -> Option<char> {
        match self.text.as_bytes().get(at) {
            Some(byte) if byte.is_ascii() => Some(char::from(*byte)),
            Some(_) => self.text.get(at..)?.chars().next(),
            None => None,
        }
    }

    fn char_before(&self, at: usize) -> Option<char> {
        match self.text.as_bytes().get(at.checked_sub(1)?) {
            Some(byte) if byte.is_ascii() => Some(char::from(*byte)),
            _ => self.text.get(..at)?.chars().next_back(),
        }
    }

    fn save(&mut self, slot: usize, value: usize) {
        if let Some(current) = self.slots.get_mut(slot) {
            let old = current.replace(value);
            self.undo.push(Undo::Slot { slot, old });
        }
    }

    /// Runs the program from `pc` to its `End`, at `target` when there is
    /// one, and returns the position there. The ways not tried yet stay in
    /// `undo` above its length at the start.
    fn run(
        &mut self,
        mut pc: usize,
        mut at: usize,
        target: Option<usize>,
    ) -> Result<Option<usize>, StepLimitError> {
        let program = self.program;
        let base = self.undo.len();
        loop {
            self.step()?;
            let next = match program.insts.get(pc) {
                Some(Inst::End) | None => {
                    if target.is_none_or(|target| target == at) {
                        return Ok(Some(at));
                    }
                    None
                }
                Some(Inst::Set(set)) => {
                    let c = self.char_at(at);
                    c.filter(|c| program.sets.get(*set).is_some_and(|set| set.contains(*c)))
                        .map(|c| (pc + 1, at + c.len_utf8()))
                }
                Some(Inst::Look(look)) => self.is_at(*look, at).then_some((pc + 1, at)),
                Some(Inst::Split(first, second)) => {
                    self.undo.push(Undo::Branch { pc: *second, at });
                    Some((*first, at))
                }
                Some(Inst::Jump(target)) => Some((*target, at)),
                Some(Inst::Save(slot)) => {
                    self.save(*slot, at);
                    Some((pc + 1, at))
                }
                Some(Inst::Close { group, register }) => {
                    if let Some(start) = self.slots.get(*register).copied().flatten() {
                        self.save(group * 2, start);
                        self.save(group * 2 + 1, at);
                    }
                    Some((pc + 1, at))
                }
                Some(Inst::LoopEnd { register, exit }) => {
                    let is_empty = self.slots.get(*register) == Some(&Some(at));
                    Some((if is_empty { *exit } else { pc + 1 }, at))
                }
                Some(Inst::SetRun { set, min, max }) => self
                    .set_run(*set, *min, *max, pc, at)?
                    .map(|end| (pc + 1, end)),
                Some(Inst::Atomic { next }) => {
                    let start = self.undo.len();
                    let end = self.run(pc + 1, at, None)?;
                    self.close(start);
                    end.map(|end| (*next, end))
                }
                Some(Inst::Around {
                    behind,
                    is_negative,
                    next,
                }) => {
                    let start = self.undo.len();
                    let found = match behind {
                        Some((least, most)) => self.run_behind(pc + 1, at, *least, *most)?,
                        None => self.run(pc + 1, at, None)?.is_some(),
                    };
                    if *is_negative {
                        self.roll_back(start);
                    } else {
                        self.close(start);
                    }
                    (found != *is_negative).then_some((*next, at))
                }
                Some(Inst::Backreference {
                    group,
                    ignores_case,
                }) => self
                    .backreference(*group, *ignores_case, at)?
                    .map(|end| (pc + 1, end)),
            };
            match next.or_else(|| self.backtrack(base)) {
                Some(next) => (pc, at) = next,
                None => return Ok(None),
            }
        }
    }

    /// Goes back to the last way not tried yet above `base`.
    fn backtrack(&mut self, base: usize) -> Option<(usize, usize)> {
        while self.undo.len() > base {
            match self.undo.pop()? {
                Undo::Branch { pc, at } => return Some((pc, at)),
                Undo::Slot { slot, old } => {
                    if let Some(slot) = self.slots.get_mut(slot) {
                        *slot = old;
                    }
                }
                Undo::Run { pc, min, at } => {
                    let at = at - self.char_before(at).map_or(1, char::len_utf8);
                    if at > min {
                        self.undo.push(Undo::Run { pc, min, at });
                    }
                    return Some((pc, at));
                }
            }
        }
        None
    }

    /// Gives up the ways above `start` and restores the slots.
    fn roll_back(&mut self, start: usize) {
        for undo in self.undo.drain(start..).rev() {
            if let Undo::Slot { slot, old } = undo
                && let Some(slot) = self.slots.get_mut(slot)
            {
                *slot = old;
            }
        }
    }

    /// Gives up the ways above `start` and keeps how to restore the slots.
    fn close(&mut self, start: usize) {
        let mut kept = start;
        for i in start..self.undo.len() {
            if matches!(self.undo.get(i), Some(Undo::Slot { .. })) {
                self.undo.swap(kept, i);
                kept += 1;
            }
        }
        self.undo.truncate(kept);
    }

    fn set_run(
        &mut self,
        set: usize,
        min: u32,
        max: Option<u32>,
        pc: usize,
        start: usize,
    ) -> Result<Option<usize>, StepLimitError> {
        let Some(set) = self.program.sets.get(set) else {
            return Ok(None);
        };
        let mut at = start;
        let mut count = 0;
        let mut least = start;
        while max.is_none_or(|max| count < max) {
            self.step()?;
            let Some(c) = self.char_at(at).filter(|c| set.contains(*c)) else {
                break;
            };
            at += c.len_utf8();
            count += 1;
            if count == min {
                least = at;
            }
        }
        if count < min {
            return Ok(None);
        }
        if at > least {
            self.undo.push(Undo::Run {
                pc: pc + 1,
                min: least,
                at,
            });
        }
        Ok(Some(at))
    }

    /// Whether the program from `pc` matches a text of `least` to `most`
    /// characters that ends at `at`, from the shortest text to the longest.
    fn run_behind(
        &mut self,
        pc: usize,
        at: usize,
        least: u32,
        most: Option<u32>,
    ) -> Result<bool, StepLimitError> {
        let mut start = at;
        let mut width = 0;
        while most.is_none_or(|most| width <= most) {
            if width >= least && self.run(pc, start, Some(at))?.is_some() {
                return Ok(true);
            }
            self.step()?;
            match self.char_before(start) {
                Some(c) => start -= c.len_utf8(),
                None => break,
            }
            width += 1;
        }
        Ok(false)
    }

    fn backreference(
        &mut self,
        group: usize,
        ignores_case: bool,
        at: usize,
    ) -> Result<Option<usize>, StepLimitError> {
        let slot = |slot| self.slots.get(slot).copied().flatten();
        let (Some(start), Some(end)) = (slot(group * 2), slot(group * 2 + 1)) else {
            return Ok(None);
        };
        let text = self.text;
        let Some(captured) = text.get(start..end) else {
            return Ok(None);
        };
        let mut at = at;
        for expected in captured.chars() {
            self.step()?;
            let Some(c) = self.char_at(at) else {
                return Ok(None);
            };
            if c != expected && !(ignores_case && folds_to(c, expected)) {
                return Ok(None);
            }
            at += c.len_utf8();
        }
        Ok(Some(at))
    }

    fn is_at(&self, look: Look, at: usize) -> bool {
        let (before, after) = (self.char_before(at), self.char_at(at));
        let is_word = |c: Option<char>| c.is_some_and(|c| in_ranges(&WORD, c));
        let is_ascii = |c: Option<char>| c.is_some_and(|c| c.is_ascii_alphanumeric() || c == '_');
        match look {
            Look::Start => at == 0,
            Look::End => after.is_none(),
            Look::StartLF => matches!(before, None | Some('\n')),
            Look::EndLF => matches!(after, None | Some('\n')),
            Look::StartCRLF => {
                matches!(before, None | Some('\n')) || (before == Some('\r') && after != Some('\n'))
            }
            Look::EndCRLF => {
                matches!(after, None | Some('\r')) || (after == Some('\n') && before != Some('\r'))
            }
            Look::WordAscii => is_ascii(before) != is_ascii(after),
            Look::WordAsciiNegate => is_ascii(before) == is_ascii(after),
            Look::WordUnicode => is_word(before) != is_word(after),
            Look::WordUnicodeNegate => is_word(before) == is_word(after),
            Look::WordStartAscii => !is_ascii(before) && is_ascii(after),
            Look::WordEndAscii => is_ascii(before) && !is_ascii(after),
            Look::WordStartUnicode => !is_word(before) && is_word(after),
            Look::WordEndUnicode => is_word(before) && !is_word(after),
            Look::WordStartHalfAscii => !is_ascii(before),
            Look::WordEndHalfAscii => !is_ascii(after),
            Look::WordStartHalfUnicode => !is_word(before),
            Look::WordEndHalfUnicode => !is_word(after),
        }
    }
}

fn folds_to(c: char, expected: char) -> bool {
    if c.is_ascii() && expected.is_ascii() {
        return c.eq_ignore_ascii_case(&expected);
    }
    let mut class = ClassUnicode::new([ClassUnicodeRange::new(c, c)]);
    class.try_case_fold_simple().is_ok()
        && class
            .iter()
            .any(|range| (range.start()..=range.end()).contains(&expected))
}
