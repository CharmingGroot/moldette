use moldette_core::{Field, OutputSchema, SpecError};
use moldette_mapper::{
    Candidate, Classifier, ClassifierRule, Condition, MapperSpec, Ops, Rule, TimestampDefaults,
    Unmatched,
};
use moldette_parser::{Format, ParserSpec};
use moldette_resp::RespSpec;

use crate::diagnostic::Report;
use crate::digest::digest;
use crate::error::{LoadError, LoadErrorKind};
use crate::fields::{ConditionPart, body_path, condition_parts, parser_field_names};
use crate::lineage::Lineage;
use crate::model::{
    CandidateEntry, ClassifierEntry, ClassifierRuleEntry, ConditionEntry, Config, FieldEntry,
    FieldTestEntry, FormatEntry, LimitsSection, MapperSection, OpEntry, ParserSection, RespSection,
    RuleEntry, SchemaEntry, SchemaRef, SourceEntry, TestEntry,
};
use crate::node::{index_path, key_path, position_at};
use crate::registry::Registry;

/// The specs built from a [`Config`]: every schema of `schemas`, and the spec
/// of each layer section present. Immutable once built; callers share it
/// behind an `Arc` and replace that `Arc` to apply a new configuration (#8).
#[derive(Debug, Clone)]
pub struct Specs {
    digest: String,
    schemas: Vec<OutputSchema>,
    parser: Option<ParserSpec>,
    mapper: Option<MapperSpec>,
    resp: Option<RespSpec>,
    report: Report,
    lineage: Option<Lineage>,
}

impl Specs {
    /// Identifies the configuration: equal [`Config`] values, read from YAML
    /// or JSON, give the same `sha256:` digest on every platform and Rust
    /// release, and different values give different digests.
    pub fn digest(&self) -> &str {
        &self.digest
    }

    /// The report of [`Config::check`], which holds warnings only because
    /// [`Config::build`] fails on an error.
    pub fn report(&self) -> &Report {
        &self.report
    }

    /// The lineage of the mapper's output schema, or `None` without a mapper
    /// section.
    pub fn lineage(&self) -> Option<&Lineage> {
        self.lineage.as_ref()
    }

    pub fn schemas(&self) -> &[OutputSchema] {
        &self.schemas
    }

    pub fn parser(&self) -> Option<&ParserSpec> {
        self.parser.as_ref()
    }

    pub fn mapper(&self) -> Option<&MapperSpec> {
        self.mapper.as_ref()
    }

    pub fn resp(&self) -> Option<&RespSpec> {
        self.resp.as_ref()
    }
}

impl Config {
    /// Calls the layer builders, one builder method per key (#3), with the
    /// caller-defined ops and formats of `registry`. An error of a layer
    /// builder is reported as [`LoadErrorKind::Spec`] at the most specific key
    /// path it can be traced to, with the position of its node as long as the
    /// configuration is the one read (#314). After the layer builders succeed,
    /// the first error of [`Config::check`] fails the build as
    /// [`LoadErrorKind::Diagnostic`].
    pub fn build(&self, registry: &Registry) -> Result<Specs, LoadError> {
        self.specs(registry).map_err(|error| {
            let position = error
                .position()
                .or_else(|| position_at(self.root()?, error.path()));
            error.with_position(position)
        })
    }

    fn specs(&self, registry: &Registry) -> Result<Specs, LoadError> {
        let schemas = output_schemas(&self.schemas)?;
        let parser = self
            .parser
            .as_ref()
            .map(|section| parser_spec(section, "parser", registry, self.limits.as_ref()))
            .transpose()?;
        let mapper = self
            .mapper
            .as_ref()
            .map(|section| mapper_spec(section, &schemas, registry, self.limits.as_ref()))
            .transpose()?;
        let resp = self
            .resp
            .as_ref()
            .map(|section| resp_spec(section, &schemas))
            .transpose()?;
        let report = self.check();
        if let Some(error) = report.first_error() {
            return Err(LoadError::from_diagnostic(error));
        }
        Ok(Specs {
            digest: digest(self),
            schemas,
            parser,
            mapper,
            resp,
            report,
            lineage: self.lineage(),
        })
    }
}

fn spec_error(error: SpecError, path: String) -> LoadError {
    LoadError::new(LoadErrorKind::Spec(error), path, None)
}

fn output_schemas(entries: &[SchemaEntry]) -> Result<Vec<OutputSchema>, LoadError> {
    let mut schemas: Vec<OutputSchema> = Vec::with_capacity(entries.len());
    for (i, entry) in entries.iter().enumerate() {
        let path = index_path("schemas", i);
        if schemas
            .iter()
            .any(|schema| schema.name() == entry.name && schema.version() == entry.version)
        {
            return Err(LoadError::new(
                LoadErrorKind::DuplicateSchema {
                    name: entry.name.clone(),
                    version: entry.version,
                },
                path,
                entry.position,
            ));
        }
        let schema = entry
            .fields
            .iter()
            .fold(
                OutputSchema::builder(&entry.name, entry.version),
                |builder, field| builder.field(output_field(field)),
            )
            .build()
            .map_err(|err| {
                let fields_path = key_path(&path, "fields");
                let names = entry.fields.iter().enumerate().map(|(k, field)| {
                    (
                        field.name.as_str(),
                        key_path(&index_path(&fields_path, k), "name"),
                    )
                });
                let located = name_error_path(&err, names)
                    .or_else(|| field_error_path(&err, &entry.fields, &fields_path))
                    .unwrap_or(path);
                spec_error(err, located)
            })?;
        schemas.push(schema);
    }
    Ok(schemas)
}

fn output_field(entry: &FieldEntry) -> Field {
    let mut field = Field::new(&entry.name, entry.ty);
    if entry.list {
        field = field.list();
    }
    if let Some(max_items) = entry.max_items {
        field = field.max_items(max_items);
    }
    let field = if entry.required {
        field.required()
    } else {
        field
    };
    if entry.deprecated {
        field.deprecated()
    } else {
        field
    }
}

fn field_error_path(err: &SpecError, fields: &[FieldEntry], fields_path: &str) -> Option<String> {
    let (k, key) = match err {
        SpecError::InvalidFieldName(name) => {
            (fields.iter().position(|field| &field.name == name)?, "name")
        }
        SpecError::InvalidArgument { name, value } if name == "max_items" => (
            fields
                .iter()
                .position(|field| field.max_items.map(|n| n.to_string()).as_ref() == Some(value))?,
            "max_items",
        ),
        _ => return None,
    };
    Some(key_path(&index_path(fields_path, k), key))
}

fn name_error_path<'n>(
    err: &SpecError,
    names: impl IntoIterator<Item = (&'n str, String)>,
) -> Option<String> {
    let (target, occurrence) = match err {
        SpecError::EmptyFieldName => ("", 0),
        SpecError::DuplicateField(name) => (name.as_str(), 1),
        _ => return None,
    };
    names
        .into_iter()
        .filter(|(name, _)| *name == target)
        .nth(occurrence)
        .map(|(_, path)| path)
}

fn resolve<'s>(
    reference: &SchemaRef,
    path: &str,
    schemas: &'s [OutputSchema],
) -> Result<&'s OutputSchema, LoadError> {
    schemas
        .iter()
        .find(|schema| schema.name() == reference.name && schema.version() == reference.version)
        .ok_or_else(|| {
            LoadError::new(
                LoadErrorKind::UnknownSchema {
                    name: reference.name.clone(),
                    version: reference.version,
                },
                path.to_owned(),
                reference.position,
            )
        })
}

fn parser_spec(
    section: &ParserSection,
    path: &str,
    registry: &Registry,
    limits: Option<&LimitsSection>,
) -> Result<ParserSpec, LoadError> {
    let format = match &section.format {
        FormatEntry::Json => Format::Json,
        FormatEntry::Delimited { delimiter } => Format::Delimited {
            delimiter: *delimiter,
        },
        FormatEntry::Regex { pattern } => Format::Regex {
            pattern: pattern.clone(),
        },
        FormatEntry::Kv {
            pair_delimiter,
            key_value_delimiter,
        } => Format::Kv {
            pair_delimiter: *pair_delimiter,
            key_value_delimiter: *key_value_delimiter,
        },
        FormatEntry::Text => Format::Text,
        FormatEntry::Custom { name, arguments } => registry.build_format(name, arguments)?,
    };
    let mut builder = section.fields.iter().fold(
        ParserSpec::builder(format),
        |builder, (name, field_path)| builder.field(name, field_path),
    );
    for (i, body) in section.bodies.iter().enumerate() {
        let body_spec = parser_spec(&body.parser, &body_path(path, i), registry, limits)?;
        builder = builder.body(&body.path, body_spec);
    }
    if section.empty_as_none {
        builder = builder.empty_as_none();
    }
    if !section.none_values.is_empty() {
        builder = builder.none_values(&section.none_values);
    }
    if !section.ignored.is_empty() {
        builder = builder.ignored(&section.ignored);
    }
    if !section.columns.is_empty() {
        builder = builder.columns(&section.columns);
    }
    if section.header {
        builder = builder.header();
    }
    builder = builder.value_end(section.value_end);
    if let Some(size) = limits.and_then(regex_size) {
        builder = builder.regex_size_limit(size);
    }
    if let Some(mib) = limits.and_then(|limits| limits.regex_cache_mib) {
        builder = builder.regex_cache_limit(bytes(mib));
    }
    if let Some(steps) = limits.and_then(|limits| limits.backtrack_steps) {
        builder = builder.backtrack_steps(steps.into());
    }
    builder.build().map_err(|err| {
        let located = parser_error_path(section, path, &err);
        let hint = path_hint(section, &err);
        let error = spec_error(err, located);
        match hint {
            Some(hint) => error.with_hint(hint),
            None => error,
        }
    })
}

fn path_hint(section: &ParserSection, err: &SpecError) -> Option<&'static str> {
    let SpecError::InvalidPath(path) = err else {
        return None;
    };
    match &section.format {
        FormatEntry::Json if !path.starts_with('/') => {
            Some("a path is a JSON Pointer, such as `/id`")
        }
        FormatEntry::Delimited { .. } if section.columns.is_empty() => {
            Some("a path is the number of a column, counted from `0`, or a name with `columns`")
        }
        FormatEntry::Delimited { .. } => Some("a path is one of the names in `columns`"),
        FormatEntry::Regex { .. } => Some("a path is the name of a group in the pattern"),
        FormatEntry::Text => Some("the only path is `text`"),
        _ => None,
    }
}

fn parser_error_path(section: &ParserSection, path: &str, err: &SpecError) -> String {
    let located = match err {
        SpecError::InvalidPath(invalid) => section
            .fields
            .iter()
            .find(|(_, field_path)| field_path == invalid)
            .map(|(name, _)| key_path(&key_path(path, "fields"), name))
            .or_else(|| {
                section
                    .bodies
                    .iter()
                    .position(|body| &body.path == invalid)
                    .map(|i| key_path(&body_path(path, i), "path"))
            })
            .or_else(|| {
                section
                    .ignored
                    .iter()
                    .position(|ignored| ignored == invalid)
                    .map(|i| index_path(&key_path(path, "ignored"), i))
            }),
        SpecError::InvalidArgument { name, .. } | SpecError::InvalidPattern { name, .. } => {
            Some(key_path(path, name))
        }
        _ => name_error_path(
            err,
            parser_field_names(section, path)
                .into_iter()
                .map(|(name, path, _)| (name, path)),
        ),
    };
    located.unwrap_or_else(|| path.to_owned())
}

fn mapper_spec(
    section: &MapperSection,
    schemas: &[OutputSchema],
    registry: &Registry,
    limits: Option<&LimitsSection>,
) -> Result<MapperSpec, LoadError> {
    let schema = resolve(&section.schema, "mapper.schema", schemas)?;
    let mut builder = MapperSpec::builder(schema.clone());
    for (i, entry) in section.classifiers.iter().enumerate() {
        let path = index_path("mapper.classifiers", i);
        builder = builder.classifier(classifier(entry, &path, registry)?);
    }
    for (i, entry) in section.rules.iter().enumerate() {
        let path = index_path("mapper.rules", i);
        builder = builder.rule(rule(entry, &path, registry)?);
    }
    if section.explicit_rules {
        builder = builder.explicit_rules();
    }
    if let Some(limits) = limits {
        if let Some(size) = regex_size(limits) {
            builder = builder.regex_size_limit(size);
        }
        if let Some(mib) = limits.regex_cache_mib {
            builder = builder.regex_cache_limit(bytes(mib));
        }
        if let Some(mib) = limits.classify_cache_mib {
            builder = builder.classify_cache_limit(bytes(mib));
        }
        if let Some(steps) = limits.backtrack_steps {
            builder = builder.backtrack_steps(steps.into());
        }
    }
    builder.build().map_err(|err| {
        let located = classifier_error_path(&section.classifiers, &err)
            .unwrap_or_else(|| rule_error_path(&section.rules, schema, &err));
        spec_error(err, located)
    })
}

fn regex_size(limits: &LimitsSection) -> Option<usize> {
    let kib = limits.regex_size_kib.map(|kib| units(kib, 1 << 10));
    kib.or_else(|| limits.regex_size_mib.map(bytes))
}

fn bytes(mib: u32) -> usize {
    units(mib, 1 << 20)
}

fn units(count: u32, unit: usize) -> usize {
    usize::try_from(count).map_or(usize::MAX, |count| count.saturating_mul(unit))
}

fn classifier(
    entry: &ClassifierEntry,
    path: &str,
    registry: &Registry,
) -> Result<Classifier, LoadError> {
    let ClassifierEntry {
        source,
        via,
        fields,
        rules,
        default,
        ..
    } = entry;
    let mut classifier = match source {
        SourceEntry::From(from) => Classifier::new(from, fields),
        SourceEntry::Coalesce(from) => Classifier::coalesce(from, fields),
        SourceEntry::Template(template) => Classifier::template(template, fields),
        SourceEntry::Constant(_) => return Err(unknown_key("constant", path)),
        SourceEntry::Candidates(_) => return Err(unknown_key("candidates", path)),
        SourceEntry::Expression(_) => return Err(unknown_key("expr", path)),
    };
    classifier = classifier.with_ops(ops(via, registry)?);
    for (i, entry) in rules.iter().enumerate() {
        let ClassifierRuleEntry {
            pattern,
            when,
            values,
        } = entry;
        let when = when.as_ref().map(|when| condition(when, registry));
        let rule = match (pattern, when.transpose()?) {
            (Some(pattern), None) => ClassifierRule::new(pattern),
            (Some(pattern), Some(when)) => ClassifierRule::new(pattern).when(when),
            (None, Some(when)) => ClassifierRule::without_pattern(when),
            (None, None) => {
                let keys = ["pattern", "when"].map(str::to_owned).to_vec();
                let path = index_path(&key_path(path, "rules"), i);
                return Err(LoadError::new(
                    LoadErrorKind::MissingOneOf(keys),
                    path,
                    None,
                ));
            }
        };
        let rule = (values.iter()).fold(rule, |rule, (field, value)| rule.value(field, value));
        classifier = classifier.rule(rule);
    }
    let with_default = |classifier: Classifier, (field, value): &(String, String)| {
        classifier.default(field, value)
    };
    Ok(default.iter().fold(classifier, with_default))
}

/// A source key that the model holds but the section at `path` does not take.
fn unknown_key(key: &str, path: &str) -> LoadError {
    LoadError::new(
        LoadErrorKind::UnknownKey(key.to_owned()),
        path.to_owned(),
        None,
    )
}

fn candidate(
    entry: &CandidateEntry,
    path: &str,
    registry: &Registry,
) -> Result<Candidate, LoadError> {
    let candidate = match &entry.source {
        SourceEntry::From(from) => Candidate::new(from),
        SourceEntry::Template(template) => Candidate::template(template),
        SourceEntry::Coalesce(_) => return Err(unknown_key("coalesce", path)),
        SourceEntry::Constant(_) => return Err(unknown_key("constant", path)),
        SourceEntry::Candidates(_) => return Err(unknown_key("candidates", path)),
        SourceEntry::Expression(_) => return Err(unknown_key("expr", path)),
    };
    Ok(candidate.with_ops(ops(&entry.via, registry)?))
}

fn rule(entry: &RuleEntry, path: &str, registry: &Registry) -> Result<Rule, LoadError> {
    let rule = match &entry.source {
        SourceEntry::From(from) => Rule::new(&entry.target, from),
        SourceEntry::Coalesce(from) => Rule::coalesce(&entry.target, from),
        SourceEntry::Constant(value) => Rule::constant(&entry.target, value),
        SourceEntry::Template(template) => Rule::template(&entry.target, template),
        SourceEntry::Candidates(entries) => {
            let path = key_path(path, "candidates");
            let candidates = (entries.iter().enumerate())
                .map(|(i, entry)| candidate(entry, &index_path(&path, i), registry))
                .collect::<Result<Vec<_>, _>>()?;
            Rule::candidates(&entry.target, candidates)
        }
        SourceEntry::Expression(text) => Rule::expression(&entry.target, text),
    };
    let rule = match &entry.fallback {
        Some(from) => rule.fallback(from),
        None => rule,
    };
    let rule = match &entry.default {
        Some(value) => rule.default(value),
        None => rule,
    };
    let rule = match &entry.when {
        Some(when) => rule.when(condition(when, registry)?),
        None => rule,
    };
    Ok(rule.with_ops(ops(&entry.via, registry)?))
}

fn ops(entries: &[OpEntry], registry: &Registry) -> Result<Ops, LoadError> {
    entries.iter().try_fold(Ops::new(), |ops, op| {
        Ok(match op {
            OpEntry::Trim => ops.trim(),
            OpEntry::Split {
                separator,
                index: Some(index),
            } => ops.split(*separator, *index),
            OpEntry::Split {
                separator,
                index: None,
            } => ops.split_all(*separator),
            OpEntry::Extract { pattern } => ops.extract(pattern),
            OpEntry::Replace { pattern, with } => ops.replace(pattern, with),
            OpEntry::Lookup {
                table,
                default,
                keep_unmatched,
            } => {
                let unmatched = match (default, keep_unmatched) {
                    (Some(value), _) => Unmatched::Value(value.clone()),
                    (None, true) => Unmatched::Keep,
                    (None, false) => Unmatched::Absent,
                };
                ops.lookup_with(table.iter().cloned(), unmatched)
            }
            OpEntry::Timestamp {
                formats,
                year,
                offset,
                time_zone,
            } => {
                let mut defaults = TimestampDefaults::new();
                if let Some(year) = year {
                    defaults = defaults.year(*year);
                }
                if let Some(offset) = offset {
                    defaults = defaults.offset(offset);
                }
                if let Some(time_zone) = time_zone {
                    defaults = defaults.time_zone(time_zone);
                }
                ops.timestamp_with(formats, defaults)
            }
            OpEntry::Classify {
                rules,
                default: None,
            } => ops.classify(rules.iter().cloned()),
            OpEntry::Classify {
                rules,
                default: Some(default),
            } => ops.classify_with(rules.iter().cloned(), default),
            OpEntry::EmptyAsNone => ops.empty_as_none(),
            OpEntry::Lowercase => ops.lowercase(),
            OpEntry::Uppercase => ops.uppercase(),
            OpEntry::Custom { name, arguments } => ops.via(registry.build_op(name, arguments)?),
        })
    })
}

fn condition(entry: &ConditionEntry, registry: &Registry) -> Result<Condition, LoadError> {
    let list = |conditions: &[ConditionEntry]| {
        conditions
            .iter()
            .map(|entry| condition(entry, registry))
            .collect::<Result<Vec<_>, _>>()
    };
    let FieldTestEntry {
        field, via, test, ..
    } = match entry {
        ConditionEntry::Test(tested) => tested,
        ConditionEntry::All(conditions) => return Ok(Condition::all(list(conditions)?)),
        ConditionEntry::Any(conditions) => return Ok(Condition::any(list(conditions)?)),
        ConditionEntry::Expression(text) => return Ok(Condition::expression(text)),
    };
    let condition = match test {
        TestEntry::Equals(text) => Condition::equals(field, text),
        TestEntry::In(texts) => Condition::one_of(field, texts),
        TestEntry::Matches(pattern) => Condition::matches(field, pattern),
        TestEntry::Exists(true) => return Ok(Condition::exists(field)),
        TestEntry::Exists(false) => return Ok(Condition::absent(field)),
        TestEntry::Compare { comparison, number } => Condition::compare(field, *comparison, number),
    };
    Ok(condition.with_ops(ops(via, registry)?))
}

/// The path in `when` of the first part that the argument `name` of an error
/// can stand for.
fn condition_path(entry: &ConditionEntry, name: &str, value: &str, path: &str) -> Option<String> {
    let list = |key: &str, conditions: &[ConditionEntry]| {
        let list_path = key_path(path, key);
        if conditions.is_empty() && name == format!("when.{key}") {
            return Some(list_path);
        }
        conditions.iter().enumerate().find_map(|(i, condition)| {
            condition_path(condition, name, value, &index_path(&list_path, i))
        })
    };
    match entry {
        ConditionEntry::All(conditions) => list("all", conditions),
        ConditionEntry::Any(conditions) => list("any", conditions),
        ConditionEntry::Test(tested) => op_path(&tested.via, name, value)
            .map(|op| key_path(path, &op))
            .or_else(|| test_path(&tested.test, name, value).map(|key| key_path(path, key))),
        ConditionEntry::Expression(_) => None,
    }
}

/// The path in `when` of the first expression `text`.
fn condition_expression_path(when: &ConditionEntry, text: &str, path: &str) -> Option<String> {
    (condition_parts(when, path).into_iter())
        .find(|(_, part)| matches!(part, ConditionPart::Expression(found) if *found == text))
        .map(|(path, _)| path)
}

fn test_path(test: &TestEntry, name: &str, value: &str) -> Option<&'static str> {
    match test {
        TestEntry::In(texts) if name == "when.in" && texts.is_empty() => Some("in"),
        TestEntry::Matches(pattern) if name == "when.matches" && pattern == value => {
            Some("matches")
        }
        _ => None,
    }
}

/// The path of the first part of a classifier that `err` can stand for.
fn classifier_error_path(classifiers: &[ClassifierEntry], err: &SpecError) -> Option<String> {
    let classifiers = || {
        (classifiers.iter().enumerate())
            .map(|(i, entry)| (index_path("mapper.classifiers", i), entry))
    };
    let (name, value) = match err {
        SpecError::InvalidArgument { name, value }
        | SpecError::InvalidPattern {
            name,
            pattern: value,
            ..
        } => (name, value),
        SpecError::InvalidExpression { text, .. } => {
            return classifiers().find_map(|(path, entry)| {
                let path = key_path(&path, "rules");
                entry.rules.iter().enumerate().find_map(|(i, rule)| {
                    let path = key_path(&index_path(&path, i), "when");
                    condition_expression_path(rule.when.as_ref()?, text, &path)
                })
            });
        }
        _ => {
            let names = classifiers().flat_map(|(path, entry)| {
                let path = key_path(&path, "fields");
                (entry.fields.iter().enumerate())
                    .map(move |(i, name)| (name.as_str(), index_path(&path, i)))
            });
            return name_error_path(err, names);
        }
    };
    classifiers().find_map(|(path, entry)| {
        classifier_argument_path(entry, name, value).map(|argument| key_path(&path, &argument))
    })
}

fn classifier_argument_path(entry: &ClassifierEntry, name: &str, value: &str) -> Option<String> {
    let part = match (name, &entry.source) {
        ("coalesce.from", SourceEntry::Coalesce(from)) if from.is_empty() => Some("coalesce"),
        ("template", SourceEntry::Template(template)) if template == value => Some("template"),
        ("classifier.fields", _) if entry.fields.is_empty() => Some("fields"),
        ("classifier.rules", _) if entry.rules.is_empty() => Some("rules"),
        _ => None,
    };
    if let Some(part) = part {
        return Some(part.to_owned());
    }
    if let Some(path) = op_path(&entry.via, name, value) {
        return Some(path);
    }
    entry.rules.iter().enumerate().find_map(|(i, rule)| {
        let path = index_path("rules", i);
        let pattern = key_path(&path, "pattern");
        let is_pattern = rule.pattern.as_deref() == Some(value)
            && (name == "classifier.pattern" || name == key_path("classifier", &pattern));
        if is_pattern {
            return Some(pattern);
        }
        let when = rule.when.as_ref()?;
        condition_path(when, name, value, &key_path(&path, "when"))
    })
}

fn rule_error_path(rules: &[RuleEntry], schema: &OutputSchema, err: &SpecError) -> String {
    let rule_path = |i: usize, suffix: &str| key_path(&index_path("mapper.rules", i), suffix);
    let of_target = |target: &str| {
        let target = target.to_owned();
        rules
            .iter()
            .enumerate()
            .filter(move |(_, rule)| rule.target == target)
    };
    let located = match err {
        SpecError::UnknownField(target) => of_target(target)
            .next()
            .map(|(i, _)| rule_path(i, "target")),
        SpecError::DuplicateRule(target) => of_target(target)
            .skip_while(|(_, rule)| rule.when.is_some())
            .nth(1)
            .map(|(i, _)| rule_path(i, "target")),
        SpecError::InvalidArgument { name, value }
        | SpecError::InvalidPattern {
            name,
            pattern: value,
            ..
        } => rules_in_schema_order(rules, schema)
            .find_map(|(i, rule)| Some(rule_path(i, &argument_path(rule, name, value)?))),
        SpecError::InvalidExpression {
            field: Some(target),
            text,
            ..
        } => of_target(target)
            .find(|(_, rule)| matches!(&rule.source, SourceEntry::Expression(own) if own == text))
            .map(|(i, _)| rule_path(i, "expr")),
        SpecError::InvalidExpression { text, .. } => {
            rules_in_schema_order(rules, schema).find_map(|(i, rule)| {
                condition_expression_path(rule.when.as_ref()?, text, &rule_path(i, "when"))
            })
        }
        _ => None,
    };
    located.unwrap_or_else(|| "mapper".to_owned())
}

fn rules_in_schema_order<'r>(
    rules: &'r [RuleEntry],
    schema: &'r OutputSchema,
) -> impl Iterator<Item = (usize, &'r RuleEntry)> + 'r {
    schema.fields().iter().flat_map(|field| {
        rules
            .iter()
            .enumerate()
            .filter(|(_, rule)| rule.target == field.name())
    })
}

fn argument_path(rule: &RuleEntry, name: &str, value: &str) -> Option<String> {
    if name == "default" {
        return (rule.default.as_deref() == Some(value)).then(|| "default".to_owned());
    }
    if matches!(&rule.source, SourceEntry::Template(template) if name == "template" && template == value)
    {
        return Some("template".to_owned());
    }
    let when = rule.when.as_ref();
    if let Some(path) = when.and_then(|when| condition_path(when, name, value, "when")) {
        return Some(path);
    }
    if name == "coalesce.from" {
        return matches!(&rule.source, SourceEntry::Coalesce(from) if from.is_empty())
            .then(|| "coalesce".to_owned());
    }
    if let SourceEntry::Candidates(candidates) = &rule.source {
        if name == "candidates" && candidates.is_empty() {
            return Some("candidates".to_owned());
        }
        let own = candidates.iter().enumerate().find_map(|(i, candidate)| {
            let argument = match &candidate.source {
                SourceEntry::Template(template) if name == "template" && template == value => {
                    Some("template".to_owned())
                }
                _ => op_path(&candidate.via, name, value),
            };
            argument.map(|argument| key_path(&index_path("candidates", i), &argument))
        });
        if own.is_some() {
            return own;
        }
    }
    op_path(&rule.via, name, value)
}

/// The path of the argument from the `via` that holds it.
fn op_path(via: &[OpEntry], name: &str, value: &str) -> Option<String> {
    via.iter().enumerate().find_map(|(j, op)| {
        let op_path = index_path("via", j);
        let argument = key_path(&op_path, name);
        match op {
            OpEntry::Split { index: None, .. } if name == "split.index" => {
                Some(key_path(&op_path, "split"))
            }
            OpEntry::Extract { pattern } if name == "extract.pattern" && pattern == value => {
                Some(argument)
            }
            OpEntry::Replace { pattern, .. } if name == "replace.pattern" && pattern == value => {
                Some(argument)
            }
            OpEntry::Replace { with, .. } if name == "replace.with" && with == value => {
                Some(argument)
            }
            OpEntry::Timestamp {
                year: Some(year), ..
            } if name == "timestamp.year" && year.to_string() == value => Some(argument),
            OpEntry::Timestamp {
                offset: Some(offset),
                ..
            } if name == "timestamp.offset" && offset == value => Some(argument),
            OpEntry::Timestamp {
                time_zone: Some(time_zone),
                ..
            } if name == "timestamp.time_zone" && time_zone == value => Some(argument),
            OpEntry::Classify { rules, .. } if name == "classify.rules" && rules.is_empty() => {
                Some(key_path(&op_path, "classify.rules"))
            }
            OpEntry::Classify { rules, .. } => {
                rules.iter().enumerate().find_map(|(k, (pattern, _))| {
                    let rule = key_path(&index_path("classify.rules", k), "pattern");
                    (pattern == value && (name == "classify.pattern" || name == rule))
                        .then(|| key_path(&op_path, &rule))
                })
            }
            OpEntry::Timestamp { formats, .. } if name == "timestamp.formats" => {
                if formats.is_empty() {
                    Some(argument)
                } else {
                    formats
                        .iter()
                        .position(|format| format == value)
                        .map(|k| index_path(&argument, k))
                }
            }
            _ => None,
        }
    })
}

fn resp_spec(section: &RespSection, schemas: &[OutputSchema]) -> Result<RespSpec, LoadError> {
    let builder = RespSpec::builder(resolve(&section.schema, "resp.schema", schemas)?.clone());
    Ok(if section.strict {
        builder.strict()
    } else {
        builder
    }
    .build())
}
