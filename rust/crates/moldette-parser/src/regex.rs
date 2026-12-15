use std::borrow::Cow;

use moldette_core::{Malformed, PatternErrorKind, RegexLimits, SpecError, check_pattern};
use regex::{CaptureLocations, Regex, RegexBuilder};

use crate::text::without_line_break;

#[derive(Debug, Clone)]
pub(crate) struct RegexGroups {
    regex: Regex,
    groups: Vec<usize>,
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
        check_pattern(pattern).map_err(invalid)?;
        let regex = RegexBuilder::new(pattern)
            .size_limit(limits.size)
            .dfa_size_limit(limits.cache)
            .build()
            .map_err(|err| invalid(compile_error_kind(&err)))?;
        let groups = names
            .iter()
            .map(|name| {
                regex
                    .capture_names()
                    .position(|group| group == Some(name.as_str()))
                    .ok_or_else(|| SpecError::InvalidPath(name.clone()))
            })
            .collect::<Result<_, _>>()?;
        Ok(Self { regex, groups })
    }

    pub(crate) fn capture_locations(&self) -> CaptureLocations {
        self.regex.capture_locations()
    }

    pub(crate) fn find<'a>(
        &self,
        raw: &'a str,
        values: &mut [Option<Cow<'a, str>>],
        locations: Option<&mut CaptureLocations>,
    ) -> Result<(), Malformed> {
        let text = without_line_break(raw);
        let mut fresh;
        let locations = match locations {
            Some(locations) => locations,
            None => {
                fresh = self.regex.capture_locations();
                &mut fresh
            }
        };
        self.regex
            .captures_read(locations, text)
            .ok_or_else(|| Malformed::new("record does not match the pattern"))?;
        for (value, &group) in values.iter_mut().zip(&self.groups) {
            *value = locations
                .get(group)
                .and_then(|(start, end)| text.get(start..end))
                .map(Cow::Borrowed);
        }
        Ok(())
    }
}

pub(crate) fn compile_error_kind(err: &regex::Error) -> PatternErrorKind {
    match err {
        regex::Error::CompiledTooBig(_) => PatternErrorKind::Limit,
        _ => PatternErrorKind::Syntax,
    }
}
