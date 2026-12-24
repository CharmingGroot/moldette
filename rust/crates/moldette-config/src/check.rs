use std::collections::{HashMap, HashSet};

use moldette_core::{matches_every_text, template_fields};
use moldette_mapper::{has_utc_name_without_offset, has_year_without_century};

use crate::diagnostic::{Diagnostic, DiagnosticKind, Report};
use crate::digest::condition_key;
use crate::fields::{condition_tests, list_field_names, parser_field_names};
use crate::model::{
    CandidateEntry, ClassifierEntry, ConditionEntry, Config, FieldTestEntry, MapperSection,
    OpEntry, RuleEntry, SchemaEntry, SourceEntry, TestEntry,
};
use crate::node::{index_path, key_path, position_at};
use crate::position::Position;

type Declared<'c> = (&'c str, String, Option<Position>);

impl Config {
    /// Checks the sections against each other, and the `timestamp` formats and
    /// classification rules of the mapper section, on the model alone, without a
    /// [`Registry`](crate::Registry). A check runs only when every section it
    /// reads is present (#14); a mapper section referencing an undefined
    /// schema is left to [`Config::build`].
    pub fn check(&self) -> Report {
        let mut diagnostics = Vec::new();
        let parsed = self
            .parser
            .as_ref()
            .map(|section| parser_field_names(section, "parser"));
        // What the rules can read, when it is known.
        let outputs = parsed.clone().map(|mut outputs| {
            outputs.extend(self.mapper.iter().flat_map(classified_fields));
            outputs
        });
        let mapper = self.mapper.as_ref().and_then(|section| {
            self.schemas
                .iter()
                .enumerate()
                .find(|(_, entry)| {
                    entry.name == section.schema.name && entry.version == section.schema.version
                })
                .map(|(i, entry)| (section, i, entry))
        });
        if let Some((section, i, entry)) = mapper {
            fields_without_rules(section, i, entry, outputs.as_deref(), &mut diagnostics);
        }
        if let (Some(outputs), Some((section, _, entry))) = (&outputs, mapper) {
            unread_fields(section, entry, outputs, &mut diagnostics);
        }
        if let (Some(parsed), Some((section, _, _))) = (&parsed, mapper) {
            classifier_fields_and_sources(section, parsed, &mut diagnostics);
        }
        if let Some((section, _, entry)) = mapper {
            rule_targets_and_sources(section, entry, outputs.as_deref(), &mut diagnostics);
        }
        if let (Some(parser), Some((section, i, entry))) = (&self.parser, mapper) {
            let lists = list_field_names(parser);
            classifier_list_sources(section, &lists, &mut diagnostics);
            list_sources(section, i, entry, &lists, &mut diagnostics);
        }
        if let Some(section) = &self.mapper {
            timestamp_formats(section, &mut diagnostics);
            let hidden = hidden_rules(section);
            if !hidden.is_empty() {
                let root = self.root();
                diagnostics.extend(hidden.into_iter().map(|found| {
                    let position = root.and_then(|root| position_at(root, found.path()));
                    found.with_position(position)
                }));
            }
        }
        let schemas = self.mapper.as_ref().zip(self.resp.as_ref());
        if let Some((mapper, resp)) = schemas.filter(|(mapper, resp)| mapper.schema != resp.schema)
        {
            diagnostics.push(Diagnostic::new(
                DiagnosticKind::SchemaMismatch {
                    name: mapper.schema.name.clone(),
                    version: mapper.schema.version,
                },
                "resp.schema".to_owned(),
                resp.schema.position,
            ));
        }
        Report::new(diagnostics)
    }
}

fn outputs_contain(outputs: &[Declared<'_>], name: &str) -> bool {
    outputs.iter().any(|(output, _, _)| *output == name)
}

fn has_rule(section: &MapperSection, name: &str) -> bool {
    section.rules.iter().any(|rule| rule.target == name)
}

fn fields_without_rules(
    section: &MapperSection,
    schema_index: usize,
    entry: &SchemaEntry,
    outputs: Option<&[Declared<'_>]>,
    diagnostics: &mut Vec<Diagnostic>,
) {
    let fields_path = key_path(&index_path("schemas", schema_index), "fields");
    for (k, field) in entry.fields.iter().enumerate() {
        if has_rule(section, &field.name) {
            continue;
        }
        let produced = outputs.map(|outputs| outputs_contain(outputs, &field.name));
        let kind = match (field.deprecated, section.explicit_rules, produced) {
            (true, false, Some(true)) => DiagnosticKind::DeprecatedField,
            (true, ..) => continue,
            (false, true, _) | (false, false, Some(false)) if field.required => {
                DiagnosticKind::AbsentRequiredField
            }
            (false, false, Some(false)) => DiagnosticKind::AbsentField,
            _ => continue,
        };
        diagnostics.push(Diagnostic::new(
            kind(field.name.clone()),
            index_path(&fields_path, k),
            field.position,
        ));
    }
}

fn unread_fields(
    section: &MapperSection,
    entry: &SchemaEntry,
    outputs: &[Declared<'_>],
    diagnostics: &mut Vec<Diagnostic>,
) {
    let mut read: HashSet<&str> = section
        .rules
        .iter()
        .enumerate()
        .flat_map(|(i, rule)| rule_sources(rule, i))
        .chain(classifier_sources(section))
        .map(|(name, _, _)| name)
        .collect();
    if !section.explicit_rules {
        read.extend(
            entry
                .fields
                .iter()
                .filter(|field| !has_rule(section, &field.name))
                .map(|field| field.name.as_str()),
        );
    }
    for (name, path, position) in outputs {
        if !read.contains(name) {
            diagnostics.push(Diagnostic::new(
                DiagnosticKind::UnreadField((*name).to_owned()),
                path.clone(),
                *position,
            ));
        }
    }
}

fn classifier_fields_and_sources(
    section: &MapperSection,
    parsed: &[Declared<'_>],
    diagnostics: &mut Vec<Diagnostic>,
) {
    for (name, path, position) in classified_fields(section) {
        if outputs_contain(parsed, name) {
            let kind = DiagnosticKind::ClassifiedParserField(name.to_owned());
            diagnostics.push(Diagnostic::new(kind, path, position));
        }
    }
    for (name, path, position) in classifier_sources(section) {
        if !outputs_contain(parsed, name) {
            let kind = DiagnosticKind::UnknownSourceField(name.to_owned());
            diagnostics.push(Diagnostic::new(kind, path, position));
        }
    }
}

fn classifier_list_sources(
    section: &MapperSection,
    lists: &[&str],
    diagnostics: &mut Vec<Diagnostic>,
) {
    let tests_presence = |path: &str| {
        (section.classifiers.iter().enumerate())
            .flat_map(|(i, classifier)| classifier_conditions(classifier, i))
            .any(|(field, tested)| field == path && matches!(tested.test, TestEntry::Exists(_)))
    };
    for (name, path, position) in classifier_sources(section) {
        if lists.contains(&name) && !tests_presence(&path) {
            let kind = DiagnosticKind::ListSourceInClassifier(name.to_owned());
            diagnostics.push(Diagnostic::new(kind, path, position));
        }
    }
}

fn rule_targets_and_sources(
    section: &MapperSection,
    entry: &SchemaEntry,
    outputs: Option<&[Declared<'_>]>,
    diagnostics: &mut Vec<Diagnostic>,
) {
    for (i, rule) in section.rules.iter().enumerate() {
        let deprecated = entry
            .fields
            .iter()
            .any(|field| field.name == rule.target && field.deprecated);
        if deprecated {
            diagnostics.push(Diagnostic::new(
                DiagnosticKind::DeprecatedField(rule.target.clone()),
                key_path(&index_path("mapper.rules", i), "target"),
                rule.target_position,
            ));
        }
        let Some(outputs) = outputs else {
            continue;
        };
        for (name, path, position) in rule_sources(rule, i) {
            if !outputs_contain(outputs, name) {
                diagnostics.push(Diagnostic::new(
                    DiagnosticKind::UnknownSourceField(name.to_owned()),
                    path,
                    position,
                ));
            }
        }
    }
}

fn list_sources(
    section: &MapperSection,
    schema_index: usize,
    entry: &SchemaEntry,
    lists: &[&str],
    diagnostics: &mut Vec<Diagnostic>,
) {
    let fields_path = key_path(&index_path("schemas", schema_index), "fields");
    for (k, field) in entry.fields.iter().enumerate() {
        let mut rules = section
            .rules
            .iter()
            .enumerate()
            .filter(|(_, rule)| rule.target == field.name)
            .map(Some)
            .peekable();
        let without_rule = rules.peek().is_none() && !section.explicit_rules;
        for rule in rules.chain(without_rule.then_some(None)) {
            let sources = match rule {
                Some((i, rule)) => rule_sources(rule, i),
                None => vec![(
                    field.name.as_str(),
                    index_path(&fields_path, k),
                    field.position,
                )],
            };
            let (templates, splitting) = rule.map_or_else(Default::default, |(i, rule)| {
                templates_and_splitting_sources(rule, &index_path("mapper.rules", i))
            });
            let conditions = rule.map_or_else(Vec::new, |(i, rule)| rule_conditions(rule, i));
            for (source, path, position) in sources {
                if !lists.contains(&source) {
                    continue;
                }
                let (field, source) = (field.name.clone(), source.to_owned());
                let tested = conditions
                    .iter()
                    .find(|(field_path, _)| *field_path == path);
                let kind = if let Some((_, tested)) = tested {
                    if matches!(tested.test, TestEntry::Exists(_)) {
                        continue;
                    }
                    DiagnosticKind::ListSourceInCondition { field, source }
                } else if templates.contains(&path) {
                    DiagnosticKind::ListSourceInTemplate { field, source }
                } else if !field_is_list(entry, &field) {
                    DiagnosticKind::ListSourceOfScalarField { field, source }
                } else if splitting.contains(&path) {
                    DiagnosticKind::SplitOfListSource { field, source }
                } else {
                    continue;
                };
                diagnostics.push(Diagnostic::new(kind, path, position));
            }
        }
    }
}

/// The candidates of the rule at `path`, each with its own path.
fn candidates<'c>(rule: &'c RuleEntry, path: &str) -> Vec<(String, &'c CandidateEntry)> {
    let SourceEntry::Candidates(candidates) = &rule.source else {
        return Vec::new();
    };
    let path = key_path(path, "candidates");
    (candidates.iter().enumerate())
        .map(|(i, candidate)| (index_path(&path, i), candidate))
        .collect()
}

/// The paths of the templates of the rule at `path`, and those of the sources
/// whose text a `split` without `index` makes into items.
fn templates_and_splitting_sources(rule: &RuleEntry, path: &str) -> (Vec<String>, Vec<String>) {
    let splits = |via: &[OpEntry]| {
        via.iter()
            .any(|op| matches!(op, OpEntry::Split { index: None, .. }))
    };
    let of_rule = splits(&rule.via);
    let mut templates = vec![key_path(path, "template")];
    let mut splitting = Vec::new();
    if of_rule {
        let sources = source_fields(&rule.source, &[], path).into_iter();
        splitting.extend(sources.map(|(_, path, _)| path));
        splitting.push(key_path(path, "fallback"));
    }
    for (path, candidate) in candidates(rule, path) {
        templates.push(key_path(&path, "template"));
        if !of_rule && splits(&candidate.via) {
            splitting.push(key_path(&path, "from"));
        }
    }
    (templates, splitting)
}

/// Each `via` of the mapper section, with its key path.
fn vias(section: &MapperSection) -> Vec<(String, &[OpEntry])> {
    let mut vias = Vec::new();
    for (i, classifier) in section.classifiers.iter().enumerate() {
        let path = index_path("mapper.classifiers", i);
        vias.push((key_path(&path, "via"), classifier.via.as_slice()));
        for (j, rule) in classifier.rules.iter().enumerate() {
            let rule_path = index_path(&key_path(&path, "rules"), j);
            vias.extend(when_vias(rule.when.as_ref(), &rule_path));
        }
    }
    for (i, rule) in section.rules.iter().enumerate() {
        let rule_path = index_path("mapper.rules", i);
        vias.extend(when_vias(rule.when.as_ref(), &rule_path));
        vias.extend(
            (candidates(rule, &rule_path).into_iter())
                .map(|(path, candidate)| (key_path(&path, "via"), candidate.via.as_slice())),
        );
        vias.push((key_path(&rule_path, "via"), &rule.via));
    }
    vias
}

fn when_vias<'c>(
    when: Option<&'c ConditionEntry>,
    rule_path: &str,
) -> impl Iterator<Item = (String, &'c [OpEntry])> {
    (when_tests(when, rule_path).into_iter())
        .map(|(path, tested)| (key_path(&path, "via"), tested.via.as_slice()))
}

fn timestamp_formats(section: &MapperSection, diagnostics: &mut Vec<Diagnostic>) {
    for (via_path, via) in vias(section) {
        for (j, op) in via.iter().enumerate() {
            let OpEntry::Timestamp {
                formats,
                offset,
                time_zone,
                ..
            } = op
            else {
                continue;
            };
            let is_local = is_local_time(offset.as_deref(), time_zone.as_deref());
            let formats_path = key_path(&index_path(&via_path, j), "timestamp.formats");
            for (k, format) in formats.iter().enumerate() {
                if has_year_without_century(format) {
                    diagnostics.push(Diagnostic::new(
                        DiagnosticKind::YearWithoutCentury(format.clone()),
                        index_path(&formats_path, k),
                        None,
                    ));
                }
                if is_local && has_utc_name_without_offset(format) {
                    diagnostics.push(Diagnostic::new(
                        DiagnosticKind::UtcNameWithoutOffset(format.clone()),
                        index_path(&formats_path, k),
                        None,
                    ));
                }
            }
        }
    }
}

/// Whether a time whose format reads no offset is read in another offset than
/// UTC.
fn is_local_time(offset: Option<&str>, time_zone: Option<&str>) -> bool {
    offset.is_some_and(|offset| !matches!(offset, "+00:00" | "-00:00"))
        || time_zone.is_some_and(|name| !matches!(name, "UTC" | "Etc/UTC" | "GMT" | "Etc/GMT"))
}

/// The classification rules that another rule keeps from applying (#324).
fn hidden_rules(section: &MapperSection) -> Vec<Diagnostic> {
    let mut diagnostics = Vec::new();
    for (i, classifier) in section.classifiers.iter().enumerate() {
        let rules: Vec<_> = (classifier.rules.iter())
            .map(|rule| (rule.pattern.as_deref(), rule.when.as_ref()))
            .collect();
        let path = key_path(&index_path("mapper.classifiers", i), "rules");
        rules_after_others(&rules, &path, &mut diagnostics);
    }
    for (via_path, via) in vias(section) {
        for (j, op) in via.iter().enumerate() {
            if let OpEntry::Classify { rules, .. } = op {
                let rules: Vec<_> = (rules.iter())
                    .map(|(pattern, _)| (Some(pattern.as_str()), None))
                    .collect();
                let path = key_path(&index_path(&via_path, j), "classify.rules");
                rules_after_others(&rules, &path, &mut diagnostics);
            }
        }
    }
    diagnostics
}

fn rules_after_others(
    rules: &[(Option<&str>, Option<&ConditionEntry>)],
    rules_path: &str,
    diagnostics: &mut Vec<Diagnostic>,
) {
    let last_with_pattern = rules.iter().rposition(|(pattern, _)| pattern.is_some());
    let mut first = HashMap::new();
    for (i, &(pattern, when)) in rules.iter().enumerate() {
        let path = index_path(rules_path, i);
        let when = when.map(condition_key);
        let earlier = [None, when]
            .iter()
            .filter_map(|&when| first.get(&(pattern, when)))
            .min();
        if let Some(&earlier) = earlier {
            let earlier = index_path(rules_path, earlier);
            diagnostics.push(Diagnostic::new(
                DiagnosticKind::RepeatedRule { earlier },
                path,
                None,
            ));
            continue;
        }
        first.insert((pattern, when), i);
        if let Some(pattern) = pattern
            && when.is_none()
            && last_with_pattern > Some(i)
            && matches_every_text(pattern)
        {
            diagnostics.push(Diagnostic::new(
                DiagnosticKind::RuleForEveryText(pattern.to_owned()),
                key_path(&path, "pattern"),
                None,
            ));
            break;
        }
    }
}

fn field_is_list(entry: &SchemaEntry, name: &str) -> bool {
    entry
        .fields
        .iter()
        .any(|field| field.name == name && field.list)
}

fn rule_sources(rule: &RuleEntry, index: usize) -> Vec<Declared<'_>> {
    let rule_path = index_path("mapper.rules", index);
    let mut sources = source_fields(&rule.source, &rule.source_positions, &rule_path);
    if let Some(fallback) = &rule.fallback {
        sources.push((
            fallback.as_str(),
            key_path(&rule_path, "fallback"),
            rule.fallback_position,
        ));
    }
    for (path, tested) in rule_conditions(rule, index) {
        sources.push((tested.field.as_str(), path, tested.field_position));
    }
    sources
}

fn source_fields<'c>(
    source: &'c SourceEntry,
    positions: &[Option<Position>],
    path: &str,
) -> Vec<Declared<'c>> {
    let position = |j: usize| positions.get(j).copied().flatten();
    match source {
        SourceEntry::Template(template) => {
            let path = key_path(path, "template");
            template_fields(template)
                .unwrap_or_default()
                .into_iter()
                .map(|name| (name, path.clone(), position(0)))
                .collect()
        }
        SourceEntry::From(name) => vec![(name.as_str(), key_path(path, "from"), position(0))],
        SourceEntry::Coalesce(names) => {
            let coalesce_path = key_path(path, "coalesce");
            names
                .iter()
                .enumerate()
                .map(|(j, name)| (name.as_str(), index_path(&coalesce_path, j), position(j)))
                .collect()
        }
        SourceEntry::Constant(_) => Vec::new(),
        SourceEntry::Candidates(candidates) => {
            let path = key_path(path, "candidates");
            (candidates.iter().enumerate())
                .flat_map(|(i, candidate)| {
                    let path = index_path(&path, i);
                    source_fields(&candidate.source, &candidate.source_positions, &path)
                })
                .collect()
        }
    }
}

/// The tests in the `when` of the rule at `path`, each with the path of its
/// condition.
fn when_tests<'c>(
    when: Option<&'c ConditionEntry>,
    path: &str,
) -> Vec<(String, &'c FieldTestEntry)> {
    when.map_or_else(Vec::new, |when| {
        condition_tests(when, &key_path(path, "when"))
    })
}

/// The tests in the `when` of a rule, each with the path of its field.
fn rule_conditions(rule: &RuleEntry, index: usize) -> Vec<(String, &FieldTestEntry)> {
    (when_tests(rule.when.as_ref(), &index_path("mapper.rules", index)).into_iter())
        .map(|(path, tested)| (key_path(&path, "field"), tested))
        .collect()
}

/// The fields the classifiers give.
fn classified_fields(section: &MapperSection) -> Vec<Declared<'_>> {
    (section.classifiers.iter().enumerate())
        .flat_map(|(i, classifier)| {
            let path = key_path(&index_path("mapper.classifiers", i), "fields");
            (classifier.fields.iter().enumerate()).map(move |(j, name)| {
                let position = classifier.field_positions.get(j).copied().flatten();
                (name.as_str(), index_path(&path, j), position)
            })
        })
        .collect()
}

/// The parser fields the classifiers read.
fn classifier_sources(section: &MapperSection) -> Vec<Declared<'_>> {
    (section.classifiers.iter().enumerate())
        .flat_map(|(i, entry)| {
            let path = index_path("mapper.classifiers", i);
            let mut sources = source_fields(&entry.source, &entry.source_positions, &path);
            sources.extend(
                (classifier_conditions(entry, i).into_iter())
                    .map(|(path, tested)| (tested.field.as_str(), path, tested.field_position)),
            );
            sources
        })
        .collect()
}

/// The tests in the rules of a classifier, each with the path of its field.
fn classifier_conditions(
    classifier: &ClassifierEntry,
    index: usize,
) -> Vec<(String, &FieldTestEntry)> {
    let path = key_path(&index_path("mapper.classifiers", index), "rules");
    (classifier.rules.iter().enumerate())
        .flat_map(|(i, rule)| when_tests(rule.when.as_ref(), &index_path(&path, i)))
        .map(|(path, tested)| (key_path(&path, "field"), tested))
        .collect()
}
