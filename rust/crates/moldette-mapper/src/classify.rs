use std::collections::BTreeMap;

use aho_corasick::AhoCorasick;
use moldette_core::{PatternErrorKind, RegexLimits, SpecError, fold_letters, required_texts};
use regex::{RegexSet, RegexSetBuilder};
use regex_automata::hybrid::dfa::{self, DFA};
use regex_automata::nfa::thompson::backtrack::{self, BoundedBacktracker};
use regex_automata::nfa::thompson::pikevm::{self, PikeVM};
use regex_automata::nfa::thompson::{Compiler, Config, WhichCaptures};
use regex_automata::util::pool::Pool;
use regex_automata::util::syntax;
use regex_automata::{Input, MatchKind, PatternSet};

/// Texts shorter than this are in most records, so searching for them does
/// not rule out enough rules.
const MIN_TEXT_BYTES: usize = 2;

/// A lazy DFA that has built more than this part of the cache limit, and more
/// than this many bytes for each byte of text, costs more than searching for
/// the required texts.
const FREE_CACHE_PART: usize = 4;
const MAX_BUILT_PER_BYTE: usize = 4;
const MIN_BYTES_PER_STATE: usize = 10;

/// A text from this length on is worth the states a lazy DFA of one pattern
/// builds for it.
const LONG_TEXT_BYTES: usize = 2048;

/// The patterns of a `classify` op or a classifier that need no backtracking.
///
/// A text is read by one lazy DFA of all patterns, which each thread drops
/// when it keeps building states instead of reusing them. Without it, a text
/// is searched for the texts the rules require, and only the rules whose texts
/// are found are tried, in order. The rules without such a text stay in one
/// [`RegexSet`] (#316).
#[derive(Debug)]
pub(crate) struct Patterns {
    /// The index in the op of each pattern of `dfa`.
    indexes: Vec<usize>,
    /// `None` when the patterns together exceed the size limit.
    dfa: Option<DFA>,
    free_cache: usize,
    texts: AhoCorasick,
    /// The positions in `rules` that each text of `texts` stands for.
    text_rules: Vec<Vec<usize>>,
    /// In the order of the op, as is `other_rules`.
    rules: Vec<Rule>,
    others: RegexSet,
    other_rules: Vec<usize>,
    scratch: Pool<Scratch, fn() -> Scratch>,
}

#[derive(Debug, Clone)]
struct Rule {
    index: usize,
    /// Lists of positions in `texts`, of each of which a match contains one.
    texts: Vec<Vec<usize>>,
    matcher: Matcher,
}

/// The buffers of a search, kept for each thread.
#[derive(Debug, Default)]
struct Scratch {
    dfa: LazyDfa,
    found_texts: Vec<bool>,
    found_rules: Vec<bool>,
    matcher: MatcherCaches,
}

#[derive(Debug, Default)]
enum LazyDfa {
    #[default]
    Unused,
    Used {
        cache: Box<dfa::Cache>,
        matches: PatternSet,
        bytes_read: usize,
    },
    Dropped,
}

impl LazyDfa {
    /// The first pattern of `dfa` that matches in `text` and that `accept`
    /// takes, or `Err` when the DFA cannot tell.
    fn find(
        &mut self,
        dfa: &DFA,
        free_cache: usize,
        text: &str,
        mut accept: impl FnMut(usize) -> bool,
    ) -> Result<Option<usize>, ()> {
        if let Self::Unused = self {
            *self = Self::Used {
                cache: Box::new(dfa.create_cache()),
                matches: PatternSet::new(dfa.pattern_len()),
                bytes_read: 0,
            };
        }
        let Self::Used {
            cache,
            matches,
            bytes_read,
        } = self
        else {
            return Err(());
        };
        matches.clear();
        let input = Input::new(text);
        let searched = dfa.try_which_overlapping_matches(cache, &input, matches);
        *bytes_read = bytes_read.saturating_add(text.len());
        let built = (cache.clear_count())
            .saturating_mul(dfa.get_config().get_cache_capacity())
            .saturating_add(cache.memory_usage());
        let is_dropped = built > free_cache.max(bytes_read.saturating_mul(MAX_BUILT_PER_BYTE));
        let found = searched.map_err(drop).map(|()| {
            let mut matches = matches.iter().map(|id| id.as_usize());
            matches.find(|&pattern| accept(pattern))
        });
        if is_dropped {
            *self = Self::Dropped;
        }
        found
    }
}

impl Clone for Patterns {
    fn clone(&self) -> Self {
        Self {
            indexes: self.indexes.clone(),
            dfa: self.dfa.clone(),
            free_cache: self.free_cache,
            texts: self.texts.clone(),
            text_rules: self.text_rules.clone(),
            rules: self.rules.clone(),
            others: self.others.clone(),
            other_rules: self.other_rules.clone(),
            scratch: Pool::new(Scratch::default),
        }
    }
}

impl Patterns {
    /// Compiles the patterns, each with the index of its rule. An error names
    /// an argument of `owner`, which is `classify` or `classifier`.
    pub(crate) fn new(
        patterns: &[(usize, &str)],
        owner: &str,
        limits: &RegexLimits,
    ) -> Result<Self, SpecError> {
        let lists: Vec<Vec<Vec<String>>> = patterns
            .iter()
            .map(|(_, pattern)| {
                let mut lists = required_texts(pattern);
                lists.retain(|texts| texts.iter().all(|text| text.len() >= MIN_TEXT_BYTES));
                lists
            })
            .collect();
        let mut uses: BTreeMap<&str, usize> = BTreeMap::new();
        for text in lists.iter().flatten().flatten() {
            *uses.entry(text).or_default() += 1;
        }
        let positions: BTreeMap<&str, usize> = uses.keys().copied().zip(0..).collect();
        // The list whose texts the fewest rules share, then the longest.
        let shared = |texts: &Vec<String>| {
            texts
                .iter()
                .map(|text| (uses.get(text.as_str()).copied(), usize::MAX - text.len()))
                .max()
        };

        let mut text_rules = vec![Vec::new(); positions.len()];
        let mut rules = Vec::new();
        let mut others = Vec::new();
        for (&(index, pattern), lists) in patterns.iter().zip(&lists) {
            let position = |text: &String| positions.get(text.as_str()).copied();
            let Some(rarest) = lists.iter().min_by_key(|texts| shared(texts)) else {
                others.push((index, pattern));
                continue;
            };
            for text in rarest.iter().filter_map(position) {
                text_rules[text].push(rules.len());
            }
            rules.push(Rule {
                index,
                texts: lists
                    .iter()
                    .map(|texts| texts.iter().filter_map(position).collect())
                    .collect(),
                matcher: Matcher::new(pattern, owner, limits)?,
            });
        }
        let texts = AhoCorasick::builder()
            .ascii_case_insensitive(true)
            .build(positions.keys())
            .map_err(|_| too_large(&format!("{owner}.rules"), ""))?;
        Ok(Self {
            indexes: patterns.iter().map(|(index, _)| *index).collect(),
            dfa: lazy_dfa(patterns, limits),
            free_cache: limits.classify_cache / FREE_CACHE_PART,
            texts,
            text_rules,
            rules,
            others: compile_set(&others, owner, limits)?,
            other_rules: others.iter().map(|(index, _)| *index).collect(),
            scratch: Pool::new(Scratch::default),
        })
    }

    /// The index of the first rule whose pattern matches anywhere in `text`.
    pub(crate) fn first_match(&self, text: &str) -> Option<usize> {
        self.find(text, |_| true)
    }

    /// The index of the first rule whose pattern matches anywhere in `text`
    /// and that `accept` takes. It is asked in the order of the rules, once
    /// for each that matches, until it takes one.
    pub(crate) fn find(&self, text: &str, mut accept: impl FnMut(usize) -> bool) -> Option<usize> {
        let mut scratch = self.scratch.get();
        if let Some(dfa) = &self.dfa {
            let mut index = None;
            let found = scratch.dfa.find(dfa, self.free_cache, text, |pattern| {
                index = self.indexes.get(pattern).copied();
                index.is_some_and(&mut accept)
            });
            if let Ok(found) = found {
                return found.and(index);
            }
        }
        self.search_texts(text, &mut scratch, accept)
    }

    fn search_texts(
        &self,
        text: &str,
        scratch: &mut Scratch,
        mut accept: impl FnMut(usize) -> bool,
    ) -> Option<usize> {
        let matches = (!self.other_rules.is_empty()).then(|| self.others.matches(text));
        let mut others = (matches.iter().flatten())
            .filter_map(|i| self.other_rules.get(i))
            .copied()
            .peekable();
        let Scratch {
            found_texts,
            found_rules,
            matcher,
            ..
        } = scratch;
        found_texts.clear();
        found_texts.resize(self.text_rules.len(), false);
        found_rules.clear();
        found_rules.resize(self.rules.len(), false);
        for found in self
            .texts
            .find_overlapping_iter(fold_letters(text).as_ref())
        {
            let found = found.pattern().as_usize();
            if !std::mem::replace(&mut found_texts[found], true) {
                for &rule in &self.text_rules[found] {
                    found_rules[rule] = true;
                }
            }
        }
        for (rule, _) in self
            .rules
            .iter()
            .zip(&*found_rules)
            .filter(|(_, found)| **found)
        {
            while let Some(other) = others.next_if(|&other| other < rule.index) {
                if accept(other) {
                    return Some(other);
                }
            }
            let contains = |texts: &Vec<usize>| texts.iter().any(|&text| found_texts[text]);
            if rule.texts.iter().all(contains)
                && rule.matcher.is_match(text, matcher)
                && accept(rule.index)
            {
                return Some(rule.index);
            }
        }
        others.find(|&other| accept(other))
    }
}

/// A lazy DFA that finds every pattern with a match, or `None` when the
/// patterns together exceed the size limit or the smallest cache is larger
/// than the cache limit.
fn lazy_dfa(patterns: &[(usize, &str)], limits: &RegexLimits) -> Option<DFA> {
    let patterns: Vec<&str> = patterns.iter().map(|(_, pattern)| *pattern).collect();
    let config = Config::new()
        .which_captures(WhichCaptures::None)
        .nfa_size_limit(Some(limits.size));
    let nfa = Compiler::new()
        .configure(config)
        .build_many(&patterns)
        .ok()?;
    let config = DFA::config()
        .match_kind(MatchKind::All)
        .unicode_word_boundary(true)
        .cache_capacity(limits.classify_cache)
        // Ends the search of a long text once the cache is full.
        .minimum_cache_clear_count(Some(0))
        .minimum_bytes_per_state(Some(patterns.len().max(MIN_BYTES_PER_STATE)));
    DFA::builder().configure(config).build_from_nfa(nfa).ok()
}

/// The engines of one pattern, each of which takes time in proportion to the
/// length of the text. Their caches belong to the thread and not to the
/// pattern, so the memory does not grow with patterns times threads.
#[derive(Debug, Clone)]
struct Matcher {
    short: BoundedBacktracker,
    /// Fails on a non-ASCII text when the pattern has a word boundary.
    long: DFA,
    /// For what the others do not take.
    any: PikeVM,
}

#[derive(Debug, Default)]
struct MatcherCaches {
    short: Option<backtrack::Cache>,
    long: Option<dfa::Cache>,
    any: Option<pikevm::Cache>,
}

impl Matcher {
    fn new(pattern: &str, owner: &str, limits: &RegexLimits) -> Result<Self, SpecError> {
        let name = format!("{owner}.pattern");
        let hir = syntax::parse(pattern).map_err(|_| SpecError::InvalidPattern {
            name: name.clone(),
            pattern: pattern.into(),
            kind: PatternErrorKind::Syntax,
        })?;
        let config = Config::new()
            .which_captures(WhichCaptures::None)
            .nfa_size_limit(Some(limits.size));
        let nfa = Compiler::new()
            .configure(config)
            .build_from_hir(&hir)
            .map_err(|_| too_large(&name, pattern))?;
        Ok(Self {
            short: BoundedBacktracker::new_from_nfa(nfa.clone())
                .map_err(|_| too_large(&name, pattern))?,
            long: DFA::builder()
                .configure(
                    DFA::config()
                        .unicode_word_boundary(true)
                        .cache_capacity(limits.cache)
                        .skip_cache_capacity_check(true),
                )
                .build_from_nfa(nfa.clone())
                .map_err(|_| too_large(&name, pattern))?,
            any: PikeVM::new_from_nfa(nfa).map_err(|_| too_large(&name, pattern))?,
        })
    }

    fn is_match(&self, text: &str, caches: &mut MatcherCaches) -> bool {
        if text.len() >= LONG_TEXT_BYTES {
            let cache = caches.long.get_or_insert_with(|| self.long.create_cache());
            cache.reset(&self.long);
            let input = Input::new(text).earliest(true);
            if let Ok(found) = self.long.try_search_fwd(cache, &input) {
                return found.is_some();
            }
        }
        let cache = (caches.short).get_or_insert_with(|| self.short.create_cache());
        cache.reset(&self.short);
        self.short.try_is_match(cache, text).unwrap_or_else(|_| {
            let cache = caches.any.get_or_insert_with(|| self.any.create_cache());
            cache.reset(&self.any);
            self.any.is_match(cache, text)
        })
    }
}

pub(crate) fn invalid_pattern(name: &str, pattern: &str, err: &regex::Error) -> SpecError {
    SpecError::InvalidPattern {
        name: name.into(),
        pattern: pattern.into(),
        kind: match err {
            regex::Error::CompiledTooBig(_) => PatternErrorKind::Limit,
            _ => PatternErrorKind::Syntax,
        },
    }
}

fn too_large(name: &str, pattern: &str) -> SpecError {
    SpecError::InvalidPattern {
        name: name.into(),
        pattern: pattern.into(),
        kind: PatternErrorKind::Limit,
    }
}

/// Compiles the patterns without a required text, each with its rule.
fn compile_set(
    rules: &[(usize, &str)],
    owner: &str,
    limits: &RegexLimits,
) -> Result<RegexSet, SpecError> {
    let build = |count: usize| {
        RegexSetBuilder::new(rules.iter().take(count).map(|(_, pattern)| pattern))
            .size_limit(limits.size)
            .dfa_size_limit(limits.classify_cache)
            .build()
    };
    build(rules.len()).map_err(|err| {
        let shorter: Vec<usize> = (1..rules.len()).collect();
        let at = shorter.partition_point(|&count| build(count).is_ok());
        let (rule, pattern) = rules.get(at).copied().unwrap_or_default();
        invalid_pattern(&format!("{owner}.rules[{rule}].pattern"), pattern, &err)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn compile(patterns: &[String]) -> Patterns {
        let patterns: Vec<_> = patterns.iter().map(String::as_str).enumerate().collect();
        Patterns::new(&patterns, "classify", &RegexLimits::default()).expect("valid patterns")
    }

    /// A fixed sequence of numbers below `limit`.
    fn numbers(mut state: u64) -> impl FnMut(usize) -> usize {
        move |limit| {
            state = state
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1);
            (state >> 33) as usize % limit
        }
    }

    #[test]
    fn finds_the_rule_a_regex_set_finds_first() {
        const PARTS: [&str; 20] = [
            "disk",
            "(?i:disk)",
            "(?i:task)",
            "order",
            "(?i:order )",
            "paid",
            "결제",
            "(?i:é)",
            r"\d+",
            r"\s*",
            ".*",
            "(paid|late)",
            "(paid|[0-9])",
            "(?:ok)?",
            "(?:ok)+",
            "^",
            "$",
            r"\b",
            "[ko]",
            "x",
        ];
        const WORDS: [&str; 16] = [
            "disk",
            "DISK",
            "di\u{17f}k",
            "dis\u{212a}",
            "Task",
            "order",
            "ORDER ",
            "paid",
            "late",
            "결제",
            "É",
            "42",
            " ",
            "ok",
            "okok",
            "x",
        ];
        let mut next = numbers(316);
        let mut scratch = Scratch::default();
        let (mut found, mut none) = (0, 0);
        for _ in 0..300 {
            let patterns: Vec<String> = (0..1 + next(12))
                .map(|_| (0..1 + next(4)).map(|_| PARTS[next(20)]).collect())
                .collect();
            let set = RegexSet::new(&patterns).expect("valid patterns");
            let compiled = compile(&patterns);
            for _ in 0..40 {
                let text: String = (0..next(7)).map(|_| WORDS[next(16)]).collect();
                let expected = set.matches(&text).iter().next();
                assert_eq!(
                    compiled.first_match(&text),
                    expected,
                    "{patterns:?} on {text:?}"
                );
                assert_eq!(
                    compiled.search_texts(&text, &mut scratch, |_| true),
                    expected,
                    "searched: {patterns:?} on {text:?}"
                );
                *(if expected.is_some() {
                    &mut found
                } else {
                    &mut none
                }) += 1;
            }
        }
        assert!(found > 1_000 && none > 1_000, "{found} {none}");
    }

    #[test]
    fn every_engine_gives_the_same_answer_for_long_texts() {
        let compiled = compile(&[
            r"disk\s+a7\s+failed".to_owned(),
            r"disk.*\d{4}.*failed".to_owned(),
            r"disk.*\bübrig".to_owned(),
        ]);
        let mut scratch = Scratch::default();
        for filler in ["disk a7 ", "disk é "] {
            for repeat in [10, 1_000, 200_000] {
                let filler = filler.repeat(repeat);
                for (end, expected) in [
                    ("2026 failed", Some(1)),
                    ("disk a7 failed", Some(0)),
                    ("übrig", Some(2)),
                    ("xübrig", None),
                ] {
                    let text = format!("{filler}{end}");
                    let found = compiled.search_texts(&text, &mut scratch, |_| true);
                    assert_eq!(found, expected, "{repeat} {end}");
                }
            }
        }
        assert!(scratch.matcher.any.is_some());
    }

    #[test]
    fn drops_a_dfa_that_keeps_building_states() {
        for (part, cache, dropped) in [(" ", 32, false), (".*", 4, true)] {
            let patterns: Vec<String> = (0..400)
                .map(|i| format!("(?i)disk{part}a{i}z{part}failed"))
                .collect();
            let patterns: Vec<_> = patterns.iter().map(String::as_str).enumerate().collect();
            let mut limits = RegexLimits::default();
            limits.classify_cache = cache << 20;
            let compiled = Patterns::new(&patterns, "classify", &limits).expect("valid patterns");
            for i in 0..3_000 {
                let rule = i * 7 % 400;
                let others: String = (0..8)
                    .map(|k| format!("a{}z ", 399 - (i * 31 + k * 57) % (400 - rule)))
                    .collect();
                let text = format!("{others}disk a{rule}z failed after disk {others}");
                assert_eq!(compiled.first_match(&text), Some(rule), "{text}");
            }
            let scratch = compiled.scratch.get();
            assert_eq!(matches!(scratch.dfa, LazyDfa::Dropped), dropped, "{part:?}");
        }
    }

    #[test]
    fn takes_more_patterns_than_the_size_limit_holds_together() {
        let patterns: Vec<String> = (0..500)
            .map(|i| format!(r"(?i)\w+\s+a{i}z\s+failed\s+code=\d+"))
            .collect();
        let compiled = compile(&patterns);
        assert!(compiled.dfa.is_none());
        assert_eq!(compiled.first_match("DISK  a499z failed code=7"), Some(499));
        assert_eq!(compiled.first_match("disk a499z failed code="), None);
    }

    #[test]
    fn keeps_only_the_rules_without_a_text_in_the_set() {
        let patterns = [r"\d+", "disk", "x", "(disk|[0-9])", "paid"].map(str::to_owned);
        let compiled = compile(&patterns);
        assert_eq!(compiled.other_rules, [0, 2, 3]);
        let rules: Vec<_> = compiled.rules.iter().map(|rule| rule.index).collect();
        assert_eq!(rules, [1, 4]);
    }
}
