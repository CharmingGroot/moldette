use std::borrow::Cow;

use moldette_core::{Malformed, SpecError};
use regex::{Regex, RegexBuilder};

use crate::text::without_line_break;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct RegexLimits {
    pub(crate) size: usize,
    pub(crate) cache: usize,
}

impl Default for RegexLimits {
    fn default() -> Self {
        Self {
            size: 10 << 20,
            cache: 2 << 20,
        }
    }
}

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
        let regex = RegexBuilder::new(pattern)
            .size_limit(limits.size)
            .dfa_size_limit(limits.cache)
            .build()
            .map_err(|_| SpecError::InvalidArgument {
                name: "pattern".into(),
                value: pattern.into(),
            })?;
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

    pub(crate) fn find<'a>(
        &self,
        raw: &'a str,
        values: &mut [Option<Cow<'a, str>>],
    ) -> Result<(), Malformed> {
        let captures = self
            .regex
            .captures(without_line_break(raw))
            .ok_or_else(|| Malformed::new("record does not match the pattern"))?;
        for (value, &group) in values.iter_mut().zip(&self.groups) {
            *value = captures
                .get(group)
                .map(|found| Cow::Borrowed(found.as_str()));
        }
        Ok(())
    }
}
