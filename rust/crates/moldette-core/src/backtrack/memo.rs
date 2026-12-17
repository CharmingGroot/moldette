use std::collections::BTreeMap;

/// What is known about an instruction at a position: whether the program
/// from there fails, or where it ends.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Outcome {
    Fails,
    Ends(usize),
}

/// The outcomes found by one search, in an open-addressing hash table.
#[derive(Default)]
pub(super) struct Memo {
    slots: Vec<Option<(u64, Outcome)>>,
    len: usize,
}

impl Memo {
    pub(super) fn get(&self, pc: usize, at: usize) -> Option<Outcome> {
        let key = key(pc, at);
        let mut i = self.first(key)?;
        loop {
            match self.slots.get(i)? {
                Some((known, outcome)) if *known == key => return Some(*outcome),
                Some(_) => i = (i + 1) & (self.slots.len() - 1),
                None => return None,
            }
        }
    }

    pub(super) fn insert(&mut self, pc: usize, at: usize, outcome: Outcome) {
        if self.len * 2 >= self.slots.len() {
            let size = (self.slots.len() * 2).max(1 << 10);
            let old = std::mem::replace(&mut self.slots, vec![None; size]);
            self.len = 0;
            for (key, outcome) in old.into_iter().flatten() {
                self.put(key, outcome);
            }
        }
        self.put(key(pc, at), outcome);
    }

    fn put(&mut self, key: u64, outcome: Outcome) {
        let Some(mut i) = self.first(key) else {
            return;
        };
        let mask = self.slots.len() - 1;
        while let Some(slot) = self.slots.get_mut(i) {
            match slot {
                Some((known, _)) if *known != key => i = (i + 1) & mask,
                _ => {
                    self.len += usize::from(slot.is_none());
                    *slot = Some((key, outcome));
                    return;
                }
            }
        }
    }

    fn first(&self, key: u64) -> Option<usize> {
        let mask = self.slots.len().checked_sub(1)?;
        let hash = key.wrapping_mul(0x9E37_79B9_7F4A_7C15) >> 32;
        usize::try_from(hash).ok().map(|hash| hash & mask)
    }
}

/// The outcomes of the runs of one search, as ranges of the positions where
/// a run starts. The start of a range is in its key and its end is past it.
#[derive(Default)]
pub(super) struct RunMemo(BTreeMap<(usize, usize), (usize, Outcome)>);

impl RunMemo {
    /// The first position from `at` on with a known outcome.
    pub(super) fn next(&self, pc: usize, at: usize) -> Option<(usize, Outcome)> {
        let before = self.0.range((pc, 0)..=(pc, at)).next_back();
        if let Some((_, (end, outcome))) = before
            && at < *end
        {
            return Some((at, *outcome));
        }
        let mut after = self.0.range((pc, at)..=(pc, usize::MAX));
        after.next().map(|((_, at), (_, outcome))| (*at, *outcome))
    }

    /// Adds the positions from `start` to before `end`, merged with the ranges
    /// that they touch.
    pub(super) fn insert(&mut self, pc: usize, mut start: usize, mut end: usize, outcome: Outcome) {
        if let Some(&(after, known)) = self.0.get(&(pc, end))
            && known == outcome
        {
            self.0.remove(&(pc, end));
            end = after;
        }
        while let Some((&key, &(known_end, known))) = self.0.range((pc, 0)..(pc, end)).next_back()
            && (known_end > start || known_end == start && known == outcome)
        {
            self.0.remove(&key);
            start = start.min(key.1);
            end = end.max(known_end);
        }
        self.0.insert((pc, start), (end, outcome));
    }
}

fn key(pc: usize, at: usize) -> u64 {
    (pc as u64) << 40 | at as u64
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_the_last_outcome_of_each_place() {
        let mut memo = Memo::default();
        assert_eq!(memo.get(0, 0), None);
        for at in 0..5000 {
            memo.insert(at % 7, at, Outcome::Fails);
        }
        memo.insert(3, 3, Outcome::Ends(9));
        assert_eq!(memo.get(3, 3), Some(Outcome::Ends(9)));
        assert_eq!(memo.get(4999 % 7, 4999), Some(Outcome::Fails));
        assert_eq!(memo.get(3, 4), None);
        assert_eq!(memo.len, 5000);
    }

    #[test]
    fn merges_the_ranges_of_a_run() {
        let mut memo = RunMemo::default();
        memo.insert(1, 10, 20, Outcome::Fails);
        memo.insert(1, 30, 40, Outcome::Ends(50));
        memo.insert(1, 5, 10, Outcome::Fails);
        memo.insert(1, 20, 30, Outcome::Fails);
        memo.insert(2, 0, 3, Outcome::Fails);
        assert_eq!(memo.0.len(), 3);
        assert_eq!(memo.next(1, 0), Some((5, Outcome::Fails)));
        assert_eq!(memo.next(1, 29), Some((29, Outcome::Fails)));
        assert_eq!(memo.next(1, 30), Some((30, Outcome::Ends(50))));
        assert_eq!(memo.next(1, 40), None);
        memo.insert(1, 25, 45, Outcome::Ends(50));
        assert_eq!(memo.next(1, 44), Some((44, Outcome::Ends(50))));
        assert_eq!(memo.next(0, 0), None);
    }
}
