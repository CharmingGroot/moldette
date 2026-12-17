use std::borrow::Cow;

use moldette_core::{BacktrackRegex, Malformed, PatternErrorKind, RegexLimits, Spans, SpecError};
use regex::{CaptureLocations, Regex, RegexBuilder};

use crate::text::without_line_break;

#[derive(Debug, Clone)]
pub(crate) struct RegexGroups {
    engine: Engine,
    groups: Vec<usize>,
}

#[derive(Debug, Clone)]
enum Engine {
    Linear(Regex),
    Backtracking { regex: BacktrackRegex, steps: u64 },
}

impl RegexGroups {
    pub(crate) fn new(
        pattern: &str,
        names: &[String],
        limits: RegexLimits,
    ) -> Result<Self, SpecError> {
        let invalid = |kind| SpecError::InvalidPattern {
            name: "pattern".into(),
            pattern: pattern.into(),
            kind,
        };
        let engine = match limits.backtracking(pattern).map_err(invalid)? {
            Some(regex) => Engine::Backtracking {
                regex,
                steps: limits.backtrack_steps,
            },
            None => RegexBuilder::new(pattern)
                .size_limit(limits.size)
                .dfa_size_limit(limits.cache)
                .build()
                .map(Engine::Linear)
                .map_err(|err| invalid(compile_error_kind(&err)))?,
        };
        let known: Vec<Option<&str>> = match &engine {
            Engine::Linear(regex) => regex.capture_names().collect(),
            Engine::Backtracking { regex, .. } => regex.group_names().collect(),
        };
        let groups = names
            .iter()
            .map(|name| {
                known
                    .iter()
                    .position(|group| *group == Some(name.as_str()))
                    .ok_or_else(|| SpecError::InvalidPath(name.clone()))
            })
            .collect::<Result<_, _>>()?;
        Ok(Self { engine, groups })
    }

    pub(crate) fn capture_locations(&self) -> Option<CaptureLocations> {
        match &self.engine {
            Engine::Linear(regex) => Some(regex.capture_locations()),
            Engine::Backtracking { .. } => None,
        }
    }

    pub(crate) fn find<'a>(
        &self,
        raw: &'a str,
        values: &mut [Option<Cow<'a, str>>],
        locations: Option<&mut CaptureLocations>,
    ) -> Result<(), Malformed> {
        let text = without_line_break(raw);
        match &self.engine {
            Engine::Linear(regex) => {
                let mut fresh;
                let locations = match locations {
                    Some(locations) => locations,
                    None => {
                        fresh = regex.capture_locations();
                        &mut fresh
                    }
                };
                regex.captures_read(locations, text).ok_or_else(no_match)?;
                self.fill(text, values, |group| locations.get(group));
            }
            Engine::Backtracking { regex, steps } => {
                let mut spans = Spans::default();
                let found = regex.find_at(text, 0, &mut spans, &mut steps.clone());
                if !found.map_err(|err| Malformed::new(err.to_string()))? {
                    return Err(no_match());
                }
                self.fill(text, values, |group| spans.get(group));
            }
        }
        Ok(())
    }

    fn fill<'a>(
        &self,
        text: &'a str,
        values: &mut [Option<Cow<'a, str>>],
        span: impl Fn(usize) -> Option<(usize, usize)>,
    ) {
        for (value, &group) in values.iter_mut().zip(&self.groups) {
            *value = span(group)
                .and_then(|(start, end)| text.get(start..end))
                .map(Cow::Borrowed);
        }
    }
}

fn no_match() -> Malformed {
    Malformed::new("record does not match the pattern")
}

pub(crate) fn compile_error_kind(err: &regex::Error) -> PatternErrorKind {
    match err {
        regex::Error::CompiledTooBig(_) => PatternErrorKind::Limit,
        _ => PatternErrorKind::Syntax,
    }
}
