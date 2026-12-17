use std::sync::LazyLock;

use regex_syntax::hir::{Class, ClassUnicode, ClassUnicodeRange, HirKind, Look};

use super::StepLimitError;
use super::memo::{Memo, Outcome, RunMemo};
use super::program::{Inst, MemoUse, Program, in_ranges};

/// The steps after which a search starts to remember, so that a short search
/// does not pay for it.
const STEPS_BEFORE_MEMO: u64 = 2000;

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
    /// A split whose second way is not tried yet.
    Branch {
        split: usize,
        at: usize,
    },
    /// A split whose second way is being tried.
    Tried {
        split: usize,
        at: usize,
    },
    Slot {
        slot: usize,
        old: Option<usize>,
    },
    /// A run of characters from `least` or before to `end` that now ends at
    /// `at`, and gives one back while it ends after `least`.
    Run {
        run: usize,
        least: usize,
        at: usize,
        end: usize,
    },
}

enum RunEnd {
    At(usize),
    Known(Outcome),
}

struct Search<'s> {
    program: &'s Program,
    text: &'s str,
    slots: &'s mut Vec<Option<usize>>,
    undo: Vec<Undo>,
    steps: u64,
    memo: Memo,
    runs: RunMemo,
    /// The steps left when the search starts to remember.
    memo_from: u64,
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
        undo: Vec::with_capacity(32),
        memo_from: steps.saturating_sub(STEPS_BEFORE_MEMO),
        steps: *steps,
        memo: Memo::default(),
        runs: RunMemo::default(),
    };
    let found = search.find(start);
    *steps = search.steps;
    slots.truncate(groups * 2);
    found
}

impl Search<'_> {
    fn find(&mut self, start: usize) -> Result<bool, StepLimitError> {
        let mut at = start;
        loop {
            let next = self.char_at(at);
            let can_start = match &self.program.first {
                Some(first) => next.is_some_and(|c| first.contains(c)),
                None => true,
            };
            if can_start {
                if self.run(0, at, None)?.is_some() {
                    return Ok(true);
                }
            } else {
                self.step()?;
            }
            match next {
                Some(c) if !self.program.is_anchored => at += c.len_utf8(),
                _ => return Ok(false),
            }
        }
    }

    fn step(&mut self) -> Result<(), StepLimitError> {
        self.steps = self.steps.checked_sub(1).ok_or(StepLimitError)?;
        Ok(())
    }

    fn char_at(&self, at: usize) -> Option<char> {
        char_at(self.text, at)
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
                        return Ok(Some(self.finish(base, at)));
                    }
                    None
                }
                Some(Inst::Set(set)) => {
                    let c = self.char_at(at);
                    c.filter(|c| program.sets.get(*set).is_some_and(|set| set.contains(*c)))
                        .map(|c| (pc + 1, at + c.len_utf8()))
                }
                Some(Inst::Look(look)) => self.is_at(*look, at).then_some((pc + 1, at)),
                Some(Inst::Split { first, memo, .. }) => {
                    match self.uses(*memo).then(|| self.memo.get(pc, at)).flatten() {
                        Some(Outcome::Ends(end)) => return Ok(Some(self.finish(base, end))),
                        Some(Outcome::Fails) => None,
                        None => {
                            self.undo.push(Undo::Branch { split: pc, at });
                            Some((*first, at))
                        }
                    }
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
                Some(Inst::SetRun {
                    set,
                    min,
                    max,
                    memo,
                }) => match self.set_run(*set, *min, *max, *memo, pc, at)? {
                    RunEnd::At(end) => Some((pc + 1, end)),
                    RunEnd::Known(Outcome::Ends(end)) => return Ok(Some(self.finish(base, end))),
                    RunEnd::Known(Outcome::Fails) => None,
                },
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
            if let Some(Undo::Run { run, least, at, .. }) = self.undo.last_mut()
                && *at > *least
            {
                let next = *run + 1;
                let set = match self.program.insts.get(next) {
                    Some(Inst::Set(set)) => self.program.sets.get(*set),
                    _ => None,
                };
                *at -= width_before(self.text, *at);
                while *at > *least
                    && self.steps > 0
                    && let Some(set) = set
                    && !char_at(self.text, *at).is_some_and(|c| set.contains(c))
                {
                    self.steps -= 1;
                    *at -= width_before(self.text, *at);
                }
                let at = *at;
                if at == *least && self.steps > self.memo_from {
                    self.undo.pop();
                }
                return Some((next, at));
            }
            match self.undo.pop()? {
                Undo::Branch { split, at } => {
                    if let Some(Inst::Split { second, memo, .. }) = self.program.insts.get(split) {
                        if self.uses(*memo) {
                            self.undo.push(Undo::Tried { split, at });
                        }
                        return Some((*second, at));
                    }
                }
                Undo::Tried { split, at } => self.remember(split, at, Outcome::Fails),
                Undo::Slot { slot, old } => {
                    if let Some(slot) = self.slots.get_mut(slot) {
                        *slot = old;
                    }
                }
                Undo::Run {
                    run, least, end, ..
                } => self.remember_run(run, least, end, Outcome::Fails),
            }
        }
        None
    }

    fn remembers(&self) -> bool {
        self.steps <= self.memo_from
    }

    /// Whether a search can use what it remembers about an instruction now.
    fn uses(&self, memo: MemoUse) -> bool {
        memo != MemoUse::Never && self.remembers()
    }

    fn keeps(&self, pc: usize, outcome: Outcome) -> bool {
        let memo = match self.program.insts.get(pc) {
            Some(Inst::Split { memo, .. } | Inst::SetRun { memo, .. }) => *memo,
            _ => MemoUse::Never,
        };
        self.uses(memo) && (outcome == Outcome::Fails || memo == MemoUse::Outcome)
    }

    /// Remembers the outcome of the split `pc` at `at`.
    fn remember(&mut self, pc: usize, at: usize, outcome: Outcome) {
        if self.keeps(pc, outcome) {
            self.memo.insert(pc, at, outcome);
        }
    }

    /// Remembers the outcome of the run `pc` at each position from `first` to
    /// `last`.
    fn remember_run(&mut self, pc: usize, first: usize, last: usize, outcome: Outcome) {
        if self.keeps(pc, outcome) {
            let end = last + self.char_at(last).map_or(1, char::len_utf8);
            self.runs.insert(pc, first, end, outcome);
        }
    }

    /// Ends a run of the program at `end`, which every instruction on the way
    /// there leads to.
    fn finish(&mut self, base: usize, end: usize) -> usize {
        if self.remembers() {
            for i in base..self.undo.len() {
                match self.undo.get(i) {
                    Some(&(Undo::Branch { split, at } | Undo::Tried { split, at })) => {
                        self.remember(split, at, Outcome::Ends(end));
                    }
                    Some(&Undo::Run { run, least, at, .. }) => {
                        self.remember_run(run, least, at, Outcome::Ends(end));
                    }
                    _ => {}
                }
            }
        }
        end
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
        memo: MemoUse,
        pc: usize,
        start: usize,
    ) -> Result<RunEnd, StepLimitError> {
        let Some(set) = self.program.sets.get(set) else {
            return Ok(RunEnd::Known(Outcome::Fails));
        };
        let mut at = start;
        let mut end = start;
        let mut count = 0;
        let mut least = start;
        let known = match self.uses(memo) {
            true => self.runs.next(pc, start),
            false => None,
        };
        let (min, max, known_at) = (
            u64::from(min),
            max.map_or(u64::MAX, u64::from),
            known.map_or(usize::MAX, |(known_at, _)| known_at),
        );
        let mut steps = self.steps;
        while count < max {
            if at == known_at
                && let Some((_, outcome)) = known
            {
                self.steps = steps;
                if at == start {
                    return Ok(RunEnd::Known(outcome));
                }
                if outcome != Outcome::Fails {
                    self.remember_run(pc, start, end, outcome);
                    return Ok(RunEnd::Known(outcome));
                }
                at = end;
                break;
            }
            if steps == 0 {
                self.steps = 0;
                return Err(StepLimitError);
            }
            steps -= 1;
            let Some(c) = char_at(self.text, at).filter(|c| set.contains(*c)) else {
                break;
            };
            end = at;
            at += c.len_utf8();
            count += 1;
            if count == min {
                least = at;
            }
        }
        self.steps = steps;
        if count < min {
            return Ok(RunEnd::Known(Outcome::Fails));
        }
        if at > least || self.uses(memo) {
            self.undo.push(Undo::Run {
                run: pc,
                least,
                at,
                end: at,
            });
        }
        Ok(RunEnd::At(at))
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

fn char_at(text: &str, at: usize) -> Option<char> {
    match text.as_bytes().get(at) {
        Some(byte) if byte.is_ascii() => Some(char::from(*byte)),
        Some(_) => text.get(at..)?.chars().next(),
        None => None,
    }
}

/// The length of the character before `at`, which is not the start.
fn width_before(text: &str, at: usize) -> usize {
    match text.as_bytes().get(at - 1) {
        Some(byte) if byte.is_ascii() => 1,
        _ => text
            .get(..at)
            .and_then(|text| text.chars().next_back())
            .map_or(1, char::len_utf8),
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
