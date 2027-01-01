use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::hash::{Hash, Hasher};
use std::io;
use std::mem;
use std::panic::RefUnwindSafe;
use std::sync::Arc;

#[cfg(feature = "time-zone")]
use jiff::tz::AmbiguousOffset;
use moldette_core::{
    BacktrackRegex, Context, PatternErrorKind, RegexLimits, Spans, SpecError, Timestamp,
    can_match_empty,
};
use regex::{CaptureLocations, Regex, RegexBuilder};

use crate::case;
use crate::classify::{Patterns, invalid_pattern};
use time::error::TryFromParsed;
use time::format_description::well_known::Rfc3339;
use time::format_description::{self, Component, OwnedFormatItem};
use time::parsing::Parsed;
use time::{Date, OffsetDateTime, PrimitiveDateTime, UtcOffset};

/// A value conversion defined by the caller and added to a rule with
/// [`Rule::via`](crate::Rule::via).
///
/// An op is a pure function of its text: it returns `None` for text it cannot
/// handle (#5) and does not panic. A panic is not caught and reaches the
/// caller of [`MapperSpec::map`](crate::MapperSpec::map) or
/// [`MapperSpec::explain`](crate::MapperSpec::explain) (#15).
pub trait Op: fmt::Debug + Send + Sync + RefUnwindSafe {
    /// Returns the converted text, borrowed from `text` or from the op where
    /// possible, or `None` when the op cannot handle `text`.
    fn apply<'a>(&'a self, text: &'a str) -> Option<Cow<'a, str>>;

    /// The name recorded for the op by
    /// [`MapperSpec::explain`](crate::MapperSpec::explain).
    fn name(&self) -> &str;
}

impl<T: Op + ?Sized> Op for Arc<T> {
    fn apply<'a>(&'a self, text: &'a str) -> Option<Cow<'a, str>> {
        (**self).apply(text)
    }

    fn name(&self) -> &str {
        (**self).name()
    }
}

/// Buffers that [`MapperSpec::map_with_scratch`](crate::MapperSpec::map_with_scratch)
/// reuses from one record to the next. Used by `moldette::Pipeline`; not part
/// of the documented API (#223).
#[doc(hidden)]
#[derive(Debug, Default)]
pub struct MapScratch {
    pub(crate) locations: Vec<CaptureLocations>,
}

#[derive(Debug, Clone)]
pub(crate) struct CustomOp(Arc<dyn Op>);

impl CustomOp {
    pub(crate) fn new(op: impl Op + 'static) -> Self {
        Self(Arc::new(op))
    }

    fn apply<'a>(&'a self, text: Cow<'a, str>) -> Option<Cow<'a, str>> {
        match text {
            Cow::Borrowed(text) => self.0.apply(text),
            Cow::Owned(text) => self
                .0
                .apply(&text)
                .map(|converted| Cow::Owned(converted.into_owned())),
        }
    }

    fn name(&self) -> &str {
        self.0.name()
    }
}

impl PartialEq for CustomOp {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

impl Eq for CustomOp {}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum DeclaredOp {
    Trim,
    Split {
        separator: char,
        index: usize,
    },
    SplitAll(char),
    Extract(String),
    Replace {
        pattern: String,
        with: String,
    },
    Lowercase,
    Uppercase,
    Lookup {
        table: Vec<(String, String)>,
        unmatched: Unmatched,
    },
    Timestamp {
        formats: Vec<String>,
        defaults: TimestampDefaults,
    },
    Classify {
        rules: Vec<(String, String)>,
        default: Option<String>,
    },
    EmptyAsNone,
    Custom(CustomOp),
}

impl DeclaredOp {
    /// Whether the op gives the text or a part of it without a search.
    pub(crate) fn takes_a_part(&self) -> bool {
        matches!(self, Self::Trim | Self::Split { .. } | Self::EmptyAsNone)
    }
}

impl Hash for DeclaredOp {
    fn hash<H: Hasher>(&self, state: &mut H) {
        mem::discriminant(self).hash(state);
        match self {
            Self::Split { separator, index } => (separator, index).hash(state),
            Self::SplitAll(separator) => separator.hash(state),
            Self::Extract(pattern) | Self::Replace { pattern, .. } => pattern.hash(state),
            Self::Lookup { table, .. } => table.hash(state),
            Self::Timestamp { formats, .. } => formats.hash(state),
            Self::Classify { rules, .. } => rules.hash(state),
            Self::Trim
            | Self::Lowercase
            | Self::Uppercase
            | Self::EmptyAsNone
            | Self::Custom(_) => {}
        }
    }
}

/// What the `lookup` op writes for a text that is not in its table (#95).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[non_exhaustive]
pub enum Unmatched {
    /// No value, so the field is reported as emptied (#5).
    #[default]
    Absent,
    /// This value.
    Value(String),
    /// The text itself.
    Keep,
}

/// Values the `timestamp` op uses for what a format does not read.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TimestampDefaults {
    year: Option<i32>,
    offset: Option<String>,
    time_zone: Option<String>,
}

impl TimestampDefaults {
    pub fn new() -> Self {
        Self::default()
    }

    pub(crate) fn from_parts(
        year: Option<i32>,
        offset: Option<String>,
        time_zone: Option<String>,
    ) -> Self {
        Self {
            year,
            offset,
            time_zone,
        }
    }

    /// The year of a text whose format reads no year. The build fails
    /// outside -9999 to 9999.
    pub fn year(mut self, year: i32) -> Self {
        self.year = Some(year);
        self
    }

    /// The UTC offset, written `+HH:MM` or `-HH:MM`, of a text whose format
    /// reads no offset; without it the text is read as UTC. The build fails
    /// on any other form and on an offset of a day or more.
    pub fn offset(mut self, offset: impl Into<String>) -> Self {
        self.offset = Some(offset.into());
        self
    }

    /// The IANA time zone, such as `Europe/Berlin`, of a text whose format
    /// reads no offset (#208). A local time that occurs twice reads the
    /// earlier offset, and one skipped by a transition moves forward by the
    /// length of the gap, as ECMAScript Temporal's `compatible` does. The
    /// build fails with [`offset`](Self::offset), on a name that is not
    /// exactly one in the bundled time zone database, and without the
    /// `time-zone` feature.
    pub fn time_zone(mut self, name: impl Into<String>) -> Self {
        self.time_zone = Some(name.into());
        self
    }

    fn compile(&self) -> Result<(Option<i32>, Zone), SpecError> {
        let year = match self.year {
            Some(year) if !(Date::MIN.year()..=Date::MAX.year()).contains(&year) => {
                return Err(invalid_argument("timestamp.year", &year.to_string()));
            }
            year => year,
        };
        let zone = match (&self.offset, &self.time_zone) {
            (Some(_), Some(name)) => return Err(invalid_argument("timestamp.time_zone", name)),
            (Some(text), None) => Zone::Fixed(
                parse_offset(text).ok_or_else(|| invalid_argument("timestamp.offset", text))?,
            ),
            (None, Some(name)) => {
                named_zone(name).ok_or_else(|| invalid_argument("timestamp.time_zone", name))?
            }
            (None, None) => Zone::Fixed(UtcOffset::UTC),
        };
        Ok((year, zone))
    }
}

#[cfg(feature = "time-zone")]
fn named_zone(name: &str) -> Option<Zone> {
    let database = jiff::tz::db();
    database
        .available()
        .any(|available| available.as_str() == name)
        .then(|| database.get(name).ok())
        .flatten()
        .map(Zone::Named)
}

#[cfg(not(feature = "time-zone"))]
fn named_zone(_name: &str) -> Option<Zone> {
    None
}

fn parse_offset(text: &str) -> Option<UtcOffset> {
    let format =
        format_description::parse_borrowed::<2>("[offset_hour sign:mandatory]:[offset_minute]")
            .ok()?;
    UtcOffset::parse(text, &format)
        .ok()
        .filter(|offset| offset.whole_seconds().unsigned_abs() < 24 * 60 * 60)
}

/// Whether a branch of a `timestamp` format reads the last two digits of a
/// year without the century or the full year of the same calendar, in which
/// case the digits give no year (#289). The answer follows the structure of
/// the format, so a branch that no text can take counts as well. `false` for
/// a format that does not compile.
pub fn has_year_without_century(format: &str) -> bool {
    format_description::parse_owned::<2>(format).is_ok_and(|item| {
        [false, true]
            .into_iter()
            .any(|iso_week| year_digits(&item, iso_week).1)
    })
}

/// Whether a branch of a `timestamp` format has the word `Z`, `UTC` or `GMT`
/// as text and reads no offset, in which case the time takes the offset of
/// the op and the word is not used (#333). The answer follows the structure
/// of the format, so a branch that no text can take counts as well. `false`
/// for a format that does not compile.
pub fn has_utc_name_without_offset(format: &str) -> bool {
    format_description::parse_owned::<2>(format)
        .is_ok_and(|item| utc_branches(&item).contains(&(true, false)))
}

/// For each branch of the item, whether it has a name of UTC as text and
/// whether it reads an offset.
fn utc_branches(item: &OwnedFormatItem) -> BTreeSet<(bool, bool)> {
    match item {
        OwnedFormatItem::StringLiteral(text) => [(names_utc(text), false)].into(),
        OwnedFormatItem::Component(component) => [(false, reads_offset(component))].into(),
        OwnedFormatItem::Compound(items) => {
            (items.iter()).fold([(false, false)].into(), |branches, item| {
                let next = utc_branches(item);
                (branches.iter())
                    .flat_map(|a| next.iter().map(|b| (a.0 || b.0, a.1 || b.1)))
                    .collect()
            })
        }
        OwnedFormatItem::Optional(item) => {
            let mut branches = utc_branches(item);
            branches.insert((false, false));
            branches
        }
        OwnedFormatItem::First(items) => items.iter().flat_map(utc_branches).collect(),
        _ => [(false, false)].into(),
    }
}

fn names_utc(text: &str) -> bool {
    text.split(|c: char| !c.is_ascii_alphanumeric())
        .any(|word| matches!(word, "Z" | "UTC" | "GMT"))
}

fn reads_offset(component: &Component) -> bool {
    matches!(
        component,
        Component::OffsetHour(_)
            | Component::UnixTimestampSecond(_)
            | Component::UnixTimestampMillisecond(_)
            | Component::UnixTimestampMicrosecond(_)
            | Component::UnixTimestampNanosecond(_)
    )
}

/// Whether some branch of the item reads no part of the year, and whether
/// some branch reads its last two digits and no other part.
fn year_digits(item: &OwnedFormatItem, iso_week: bool) -> (bool, bool) {
    match item {
        OwnedFormatItem::Component(component) => match year_part(component) {
            Some((system, last_two)) if system == iso_week => (false, last_two),
            _ => (true, false),
        },
        OwnedFormatItem::Compound(items) => {
            let parts: Vec<_> = items
                .iter()
                .map(|item| year_digits(item, iso_week))
                .collect();
            (
                parts.iter().all(|(none, _)| *none),
                parts.iter().all(|(none, alone)| *none || *alone)
                    && parts.iter().any(|(_, alone)| *alone),
            )
        }
        OwnedFormatItem::Optional(item) => (true, year_digits(item, iso_week).1),
        OwnedFormatItem::First(items) if !items.is_empty() => {
            let parts = items.iter().map(|item| year_digits(item, iso_week));
            parts.fold((false, false), |(none, alone), part| {
                (none || part.0, alone || part.1)
            })
        }
        _ => (true, false),
    }
}

/// Whether a year component belongs to the ISO week year, and whether it is
/// the last two digits.
fn year_part(component: &Component) -> Option<(bool, bool)> {
    match component {
        Component::CalendarYearLastTwo(_) => Some((false, true)),
        Component::IsoYearLastTwo(_) => Some((true, true)),
        Component::CalendarYearFullExtendedRange(_)
        | Component::CalendarYearFullStandardRange(_)
        | Component::CalendarYearCenturyExtendedRange(_)
        | Component::CalendarYearCenturyStandardRange(_) => Some((false, false)),
        Component::IsoYearFullExtendedRange(_)
        | Component::IsoYearFullStandardRange(_)
        | Component::IsoYearCenturyExtendedRange(_)
        | Component::IsoYearCenturyStandardRange(_) => Some((true, false)),
        _ => None,
    }
}

#[derive(Debug, Clone)]
pub(crate) struct TimeReader {
    formats: Vec<OwnedFormatItem>,
    year: Option<i32>,
    zone: Zone,
}

#[derive(Debug, Clone)]
enum Zone {
    Fixed(UtcOffset),
    #[cfg(feature = "time-zone")]
    Named(jiff::tz::TimeZone),
}

impl Zone {
    fn assume(&self, time: PrimitiveDateTime) -> Option<OffsetDateTime> {
        match self {
            Self::Fixed(offset) => Some(time.assume_offset(*offset)),
            #[cfg(feature = "time-zone")]
            Self::Named(zone) => {
                let local = jiff::civil::DateTime::new(
                    i16::try_from(time.year()).ok()?,
                    i8::try_from(u8::from(time.month())).ok()?,
                    i8::try_from(time.day()).ok()?,
                    i8::try_from(time.hour()).ok()?,
                    i8::try_from(time.minute()).ok()?,
                    i8::try_from(time.second()).ok()?,
                    i32::try_from(time.nanosecond()).ok()?,
                )
                .ok()?;
                let (read, written) = match zone.to_ambiguous_timestamp(local).offset() {
                    AmbiguousOffset::Unambiguous { offset } => (offset, offset),
                    AmbiguousOffset::Gap { before, after } => (before, after),
                    AmbiguousOffset::Fold { before, .. } => (before, before),
                };
                let offset =
                    |offset: jiff::tz::Offset| UtcOffset::from_whole_seconds(offset.seconds()).ok();
                time.assume_offset(offset(read)?)
                    .checked_to_offset(offset(written)?)
            }
        }
    }
}

#[derive(Debug, Clone)]
pub(crate) enum CompiledOp {
    Trim,
    Split {
        separator: char,
        index: usize,
    },
    SplitAll(char),
    Extract {
        regex: Regex,
        slot: usize,
    },
    Replace {
        regex: Regex,
        with: Vec<Piece>,
    },
    Lowercase,
    Uppercase,
    Lookup {
        table: BTreeMap<String, String>,
        unmatched: Unmatched,
    },
    Timestamp(TimeReader),
    Classify {
        patterns: Box<Patterns>,
        values: Vec<String>,
        default: Option<String>,
    },
    Backtracking {
        op: BacktrackOp,
        steps: u64,
    },
    EmptyAsNone,
    Custom(CustomOp),
}

/// The ops whose patterns need backtracking.
#[derive(Debug, Clone)]
pub(crate) enum BacktrackOp {
    Extract(BacktrackRegex),
    Replace {
        regex: BacktrackRegex,
        with: Vec<Piece>,
    },
    Classify {
        /// The patterns without backtracking.
        patterns: Box<Patterns>,
        backtracking: Vec<(usize, BacktrackRegex)>,
        values: Vec<String>,
        default: Option<String>,
    },
}

impl DeclaredOp {
    pub(crate) fn compile(&self, limits: &RegexLimits) -> Result<CompiledOp, SpecError> {
        Ok(match self {
            Self::Trim => CompiledOp::Trim,
            Self::Lowercase => CompiledOp::Lowercase,
            Self::Uppercase => CompiledOp::Uppercase,
            Self::Split { separator, index } => CompiledOp::Split {
                separator: *separator,
                index: *index,
            },
            Self::SplitAll(separator) => CompiledOp::SplitAll(*separator),
            Self::Extract(pattern) => {
                let compiled = compile(pattern, "extract.pattern", limits)?;
                if compiled.group_names().len() != 2 {
                    return Err(SpecError::InvalidPattern {
                        name: "extract.pattern".into(),
                        pattern: pattern.clone(),
                        kind: PatternErrorKind::CaptureGroups,
                    });
                }
                match compiled {
                    Pattern::Linear(regex) => CompiledOp::Extract { regex, slot: 0 },
                    Pattern::Backtracking(regex) => CompiledOp::Backtracking {
                        op: BacktrackOp::Extract(regex),
                        steps: limits.backtrack_steps,
                    },
                }
            }
            Self::Replace { pattern, with } => {
                let compiled = compile(pattern, "replace.pattern", limits)?;
                let is_empty = match &compiled {
                    Pattern::Linear(_) => can_match_empty(pattern),
                    Pattern::Backtracking(regex) => regex.can_match_empty(),
                };
                if is_empty {
                    return Err(invalid_argument("replace.pattern", pattern));
                }
                let with = replacement(with, &compiled.group_names())
                    .ok_or_else(|| invalid_argument("replace.with", with))?;
                match compiled {
                    Pattern::Linear(regex) => CompiledOp::Replace { regex, with },
                    Pattern::Backtracking(regex) => CompiledOp::Backtracking {
                        op: BacktrackOp::Replace { regex, with },
                        steps: limits.backtrack_steps,
                    },
                }
            }
            Self::Lookup { table, unmatched } => {
                let mut compiled = BTreeMap::new();
                for (key, value) in table {
                    compiled.entry(key.clone()).or_insert_with(|| value.clone());
                }
                CompiledOp::Lookup {
                    table: compiled,
                    unmatched: unmatched.clone(),
                }
            }
            Self::Timestamp { formats, .. } if formats.is_empty() => {
                return Err(invalid_argument("timestamp.formats", ""));
            }
            Self::Timestamp { formats, defaults } => {
                let formats = formats
                    .iter()
                    .map(|format| {
                        format_description::parse_owned::<2>(format)
                            .map_err(|_| invalid_argument("timestamp.formats", format))
                    })
                    .collect::<Result<_, _>>()?;
                let (year, zone) = defaults.compile()?;
                CompiledOp::Timestamp(TimeReader {
                    formats,
                    year,
                    zone,
                })
            }
            Self::Classify { rules, .. } if rules.is_empty() => {
                return Err(invalid_argument("classify.rules", ""));
            }
            Self::Classify { rules, default } => {
                let mut linear = Vec::new();
                let mut backtracking = Vec::new();
                for (i, (pattern, _)) in rules.iter().enumerate() {
                    match backtracking_pattern(pattern, "classify.pattern", limits)? {
                        None => linear.push((i, pattern.as_str())),
                        Some(regex) => backtracking.push((i, regex)),
                    }
                }
                let patterns = Box::new(Patterns::new(&linear, "classify", limits)?);
                let values = rules.iter().map(|(_, value)| value.clone()).collect();
                let default = default.clone();
                if backtracking.is_empty() {
                    CompiledOp::Classify {
                        patterns,
                        values,
                        default,
                    }
                } else {
                    CompiledOp::Backtracking {
                        op: BacktrackOp::Classify {
                            patterns,
                            backtracking,
                            values,
                            default,
                        },
                        steps: limits.backtrack_steps,
                    }
                }
            }
            Self::EmptyAsNone => CompiledOp::EmptyAsNone,
            Self::Custom(op) => CompiledOp::Custom(op.clone()),
        })
    }
}

pub(crate) enum Pattern {
    Linear(Regex),
    Backtracking(BacktrackRegex),
}

impl Pattern {
    fn group_names(&self) -> Vec<Option<&str>> {
        match self {
            Self::Linear(regex) => regex.capture_names().collect(),
            Self::Backtracking(regex) => regex.group_names().collect(),
        }
    }
}

/// The compiled pattern when it needs backtracking, or `None`.
pub(crate) fn backtracking_pattern(
    pattern: &str,
    name: &str,
    limits: &RegexLimits,
) -> Result<Option<BacktrackRegex>, SpecError> {
    limits
        .backtracking(pattern)
        .map_err(|kind| SpecError::InvalidPattern {
            name: name.into(),
            pattern: pattern.into(),
            kind,
        })
}

pub(crate) fn compile(
    pattern: &str,
    name: &str,
    limits: &RegexLimits,
) -> Result<Pattern, SpecError> {
    match backtracking_pattern(pattern, name, limits)? {
        Some(regex) => Ok(Pattern::Backtracking(regex)),
        None => RegexBuilder::new(pattern)
            .size_limit(limits.size)
            .dfa_size_limit(limits.cache)
            .build()
            .map(Pattern::Linear)
            .map_err(|err| invalid_pattern(name, pattern, &err)),
    }
}

#[derive(Debug, Clone)]
pub(crate) enum Piece {
    Text(String),
    Group(usize),
}

fn replacement(with: &str, groups: &[Option<&str>]) -> Option<Vec<Piece>> {
    let mut pieces = Vec::new();
    let mut text = String::new();
    let mut rest = with;
    while let Some(at) = rest.find('$') {
        text.push_str(rest.get(..at)?);
        rest = rest.get(at + 1..)?;
        if let Some(after) = rest.strip_prefix('$') {
            text.push('$');
            rest = after;
            continue;
        }
        let (name, after) = rest.strip_prefix('{')?.split_once('}')?;
        let index = if !name.is_empty() && name.bytes().all(|byte| byte.is_ascii_digit()) {
            name.parse().ok().filter(|&index| index < groups.len())?
        } else {
            groups.iter().position(|group| *group == Some(name))?
        };
        if !text.is_empty() {
            pieces.push(Piece::Text(std::mem::take(&mut text)));
        }
        pieces.push(Piece::Group(index));
        rest = after;
    }
    text.push_str(rest);
    if !text.is_empty() {
        pieces.push(Piece::Text(text));
    }
    Some(pieces)
}

fn replace_all<'a>(regex: &Regex, with: &[Piece], text: Cow<'a, str>) -> Option<Cow<'a, str>> {
    let mut out = String::new();
    let mut last = 0;
    if with.iter().any(|piece| matches!(piece, Piece::Group(_))) {
        for captures in regex.captures_iter(&text) {
            let whole = captures.get(0)?;
            out.push_str(text.get(last..whole.start())?);
            expand(&mut out, with, |group| Some(captures.get(group)?.as_str()));
            last = whole.end();
        }
    } else {
        for found in regex.find_iter(&text) {
            out.push_str(text.get(last..found.start())?);
            expand(&mut out, with, |_| None);
            last = found.end();
        }
    }
    if last == 0 {
        return Some(text);
    }
    out.push_str(text.get(last..)?);
    Some(Cow::Owned(out))
}

fn expand<'t>(out: &mut String, with: &[Piece], group: impl Fn(usize) -> Option<&'t str>) {
    for piece in with {
        match piece {
            Piece::Text(text) => out.push_str(text),
            Piece::Group(index) => out.push_str(group(*index).unwrap_or("")),
        }
    }
}

impl BacktrackOp {
    /// The text of the op, or `None` when it has none or runs out of `steps`.
    fn apply<'a>(&'a self, text: Cow<'a, str>, mut steps: u64) -> Option<Cow<'a, str>> {
        let mut spans = Spans::default();
        match self {
            Self::Extract(regex) => substring(text, |text| {
                regex.find_at(text, 0, &mut spans, &mut steps).ok()?;
                let (start, end) = spans.get(1)?;
                text.get(start..end)
            }),
            Self::Replace { regex, with } => {
                let mut out = String::new();
                let mut last = 0;
                while regex.find_at(&text, last, &mut spans, &mut steps).ok()? {
                    let (start, end) = spans.get(0)?;
                    out.push_str(text.get(last..start)?);
                    expand(&mut out, with, |group| {
                        let (start, end) = spans.get(group)?;
                        text.get(start..end)
                    });
                    last = end;
                }
                if last == 0 {
                    return Some(text);
                }
                out.push_str(text.get(last..)?);
                Some(Cow::Owned(out))
            }
            Self::Classify {
                patterns,
                backtracking,
                values,
                default,
            } => {
                let mut first = patterns.first_match(&text);
                for (rule, regex) in backtracking {
                    if first.is_some_and(|first| first < *rule) {
                        break;
                    }
                    if regex.find_at(&text, 0, &mut spans, &mut steps).ok()? {
                        first = Some(*rule);
                        break;
                    }
                }
                first
                    .and_then(|rule| values.get(rule))
                    .or(default.as_ref())
                    .map(|value| Cow::Borrowed(value.as_str()))
            }
        }
    }
}

pub(crate) fn invalid_argument(name: &str, value: &str) -> SpecError {
    SpecError::InvalidArgument {
        name: name.to_owned(),
        value: value.to_owned(),
    }
}

impl CompiledOp {
    pub(crate) fn name(&self) -> &str {
        match self {
            Self::Trim => "trim",
            Self::Split { .. } | Self::SplitAll(_) => "split",
            Self::Extract { .. } => "extract",
            Self::Replace { .. } => "replace",
            Self::Lowercase => "lowercase",
            Self::Uppercase => "uppercase",
            Self::Lookup { .. } => "lookup",
            Self::Timestamp(_) => "timestamp",
            Self::Classify { .. } => "classify",
            Self::Backtracking { op, .. } => match op {
                BacktrackOp::Extract(_) => "extract",
                BacktrackOp::Replace { .. } => "replace",
                BacktrackOp::Classify { .. } => "classify",
            },
            Self::EmptyAsNone => "empty_as_none",
            Self::Custom(op) => op.name(),
        }
    }

    pub(crate) fn apply<'a>(
        &'a self,
        text: Cow<'a, str>,
        context: &Context,
        scratch: &mut MapScratch,
    ) -> Option<Cow<'a, str>> {
        match self {
            Self::Trim => substring(text, |text| Some(text.trim())),
            Self::Split { separator, index } => {
                substring(text, |text| text.split(*separator).nth(*index))
            }
            Self::SplitAll(_) => Some(text),
            Self::Extract { regex, slot } => match scratch.locations.get_mut(*slot) {
                Some(locations) => substring(text, |text| {
                    regex.captures_read(locations, text)?;
                    let (start, end) = locations.get(1)?;
                    text.get(start..end)
                }),
                None => substring(text, |text| Some(regex.captures(text)?.get(1)?.as_str())),
            },
            Self::Replace { regex, with } => replace_all(regex, with, text),
            Self::Lowercase => Some(case::lowercase(text)),
            Self::Uppercase => Some(case::uppercase(text)),
            Self::Lookup { table, unmatched } => match table.get(text.as_ref()) {
                Some(value) => Some(Cow::Borrowed(value.as_str())),
                None => match unmatched {
                    Unmatched::Absent => None,
                    Unmatched::Value(value) => Some(Cow::Borrowed(value.as_str())),
                    Unmatched::Keep => Some(text),
                },
            },
            Self::Timestamp(reader) => reader
                .read(&text, context.reference())
                .and_then(|time| time.format(&Rfc3339).ok())
                .map(Cow::Owned),
            Self::Classify {
                patterns,
                values,
                default,
            } => patterns
                .first_match(&text)
                .and_then(|index| values.get(index))
                .or(default.as_ref())
                .map(|value| Cow::Borrowed(value.as_str())),
            Self::Backtracking { op, steps } => op.apply(text, *steps),
            Self::EmptyAsNone => (!text.is_empty()).then_some(text),
            Self::Custom(op) => op.apply(text),
        }
    }
}

pub(crate) fn items<'a>(text: Cow<'a, str>, list_op: Option<&CompiledOp>) -> Vec<Cow<'a, str>> {
    match (list_op, text) {
        (Some(CompiledOp::SplitAll(separator)), Cow::Borrowed(text)) => {
            text.split(*separator).map(Cow::Borrowed).collect()
        }
        (Some(CompiledOp::SplitAll(separator)), Cow::Owned(text)) => text
            .split(*separator)
            .map(|part| Cow::Owned(part.to_owned()))
            .collect(),
        (_, text) => vec![text],
    }
}

fn substring<'a>(
    text: Cow<'a, str>,
    select: impl FnOnce(&str) -> Option<&str>,
) -> Option<Cow<'a, str>> {
    match text {
        Cow::Borrowed(text) => select(text).map(Cow::Borrowed),
        Cow::Owned(text) => select(&text).map(|part| Cow::Owned(part.to_owned())),
    }
}

impl TimeReader {
    pub(crate) fn read_rfc3339(
        &self,
        text: &str,
        reference: Option<Timestamp>,
    ) -> Option<OffsetDateTime> {
        self.read(text, reference)
            .filter(|time| time.format_into(&mut io::sink(), &Rfc3339).is_ok())
    }

    fn read(&self, text: &str, reference: Option<Timestamp>) -> Option<OffsetDateTime> {
        self.formats
            .iter()
            .find_map(|format| self.parse(text, format, reference))
    }

    fn parse(
        &self,
        text: &str,
        format: &OwnedFormatItem,
        reference: Option<Timestamp>,
    ) -> Option<OffsetDateTime> {
        let mut parsed = Parsed::new();
        parsed
            .parse_item(text.as_bytes(), format)
            .ok()
            .filter(|rest| rest.is_empty())?;
        // A format that reads no time of day reads the start of the day.
        if parsed.hour_24().is_none() && parsed.hour_12().is_none() {
            parsed.set_hour_24(0)?;
            parsed.set_minute(0)?;
            parsed.set_second(0)?;
        }
        let reads_year = parsed.year().is_some()
            || (parsed.year_century().is_some() && parsed.year_last_two().is_some());
        match (reads_year, self.year, reference) {
            (false, Some(year), _) => {
                parsed.set_year(year)?;
                self.complete(parsed)
            }
            (false, None, Some(reference)) => self.nearest_year(parsed, reference),
            _ => self.complete(parsed),
        }
    }

    fn nearest_year(&self, parsed: Parsed, reference: Timestamp) -> Option<OffsetDateTime> {
        let reference = OffsetDateTime::from_unix_timestamp(reference.seconds()).ok()?;
        let year = reference.year();
        [year - 1, year, year + 1]
            .into_iter()
            .filter_map(|candidate| {
                let mut parsed = parsed;
                parsed.set_year(candidate)?;
                self.complete(parsed)
            })
            .min_by_key(|time| (*time - reference).unsigned_abs())
    }

    fn complete(&self, parsed: Parsed) -> Option<OffsetDateTime> {
        match OffsetDateTime::try_from(parsed) {
            Ok(timestamp) => Some(timestamp),
            Err(TryFromParsed::InsufficientInformation) => {
                self.zone.assume(PrimitiveDateTime::try_from(parsed).ok()?)
            }
            Err(_) => None,
        }
    }
}
