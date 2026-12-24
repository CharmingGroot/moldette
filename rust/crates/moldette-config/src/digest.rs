use moldette_core::Type;
use moldette_mapper::Comparison;
use moldette_parser::ValueEnd;
use sha2::{Digest, Sha256};

use crate::arguments::Arguments;
use crate::model::{
    BodyEntry, CandidateEntry, ClassifierEntry, ClassifierRuleEntry, ConditionEntry, Config,
    FieldEntry, FieldTestEntry, FormatEntry, LimitsSection, MapperSection, OpEntry, ParserSection,
    RespSection, RuleEntry, SchemaEntry, SchemaRef, SourceEntry, TestEntry,
};
use crate::node::{Node, NodeValue, Scalar};

pub(crate) fn digest(config: &Config) -> String {
    let mut encoder = Encoder(Sha256::new());
    encoder.config(config);
    let hex: String = encoder
        .0
        .finalize()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    format!("sha256:{hex}")
}

/// Equal for equal conditions only.
pub(crate) fn condition_key(condition: &ConditionEntry) -> [u8; 32] {
    let mut encoder = Encoder(Sha256::new());
    encoder.condition(condition);
    encoder.0.finalize().into()
}

struct Encoder(Sha256);

impl Encoder {
    fn tag(&mut self, tag: u8) {
        self.0.update([tag]);
    }

    fn number(&mut self, value: u64) {
        self.0.update(value.to_le_bytes());
    }

    fn size(&mut self, value: usize) {
        self.number(value as u64);
    }

    fn flag(&mut self, value: bool) {
        self.tag(u8::from(value));
    }

    fn character(&mut self, value: char) {
        self.number(u64::from(value));
    }

    fn text(&mut self, text: &str) {
        self.size(text.len());
        self.0.update(text.as_bytes());
    }

    fn list<T>(&mut self, items: &[T], encode: impl Fn(&mut Self, &T)) {
        self.size(items.len());
        for item in items {
            encode(self, item);
        }
    }

    fn option<T>(&mut self, item: Option<&T>, encode: impl Fn(&mut Self, &T)) {
        match item {
            Some(item) => {
                self.tag(1);
                encode(self, item);
            }
            None => self.tag(0),
        }
    }

    fn pairs(&mut self, pairs: &[(String, String)]) {
        self.list(pairs, |encoder, (key, value)| {
            encoder.text(key);
            encoder.text(value);
        });
    }

    fn config(&mut self, config: &Config) {
        let Config {
            schemas,
            parser,
            mapper,
            resp,
            limits,
            source: _,
        } = config;
        self.list(schemas, Self::schema);
        self.option(parser.as_ref(), Self::parser);
        self.option(mapper.as_ref(), Self::mapper);
        self.option(resp.as_ref(), Self::resp);
        if let Some(limits) = limits {
            self.limits(limits);
        }
    }

    fn limits(&mut self, section: &LimitsSection) {
        let LimitsSection {
            regex_size_mib,
            regex_size_kib,
            regex_cache_mib,
            classify_cache_mib,
            backtrack_steps,
        } = section;
        let limit = |encoder: &mut Self, mib: &u32| encoder.number(u64::from(*mib));
        if let Some(kib) = regex_size_kib {
            self.tag(2);
            self.number(u64::from(*kib));
        } else {
            self.option(regex_size_mib.as_ref(), limit);
        }
        self.option(regex_cache_mib.as_ref(), limit);
        self.option(classify_cache_mib.as_ref(), limit);
        if let Some(steps) = backtrack_steps {
            self.number(u64::from(*steps));
        }
    }

    fn schema(&mut self, entry: &SchemaEntry) {
        let SchemaEntry {
            name,
            version,
            fields,
            position: _,
        } = entry;
        self.text(name);
        self.number(u64::from(*version));
        self.list(fields, Self::field);
    }

    #[deny(
        clippy::wildcard_enum_match_arm,
        reason = "a new variant needs an arm of its own (#353)"
    )]
    fn field(&mut self, entry: &FieldEntry) {
        let FieldEntry {
            name,
            ty,
            required,
            deprecated,
            list,
            max_items,
            position: _,
        } = entry;
        self.text(name);
        let scalar = match ty {
            Type::String => 0,
            Type::Int => 1,
            Type::Float => 2,
            Type::Bool => 3,
            Type::Timestamp => 4,
            Type::Ip => 5,
            _ => {
                self.text(&ty.to_string());
                12
            }
        };
        self.tag(if *list { scalar + 6 } else { scalar });
        self.flag(*required);
        self.flag(*deprecated);
        if *list {
            self.option(max_items.as_ref(), |encoder, max_items| {
                encoder.size(*max_items)
            });
        }
    }

    fn parser(&mut self, section: &ParserSection) {
        let ParserSection {
            format,
            fields,
            bodies,
            empty_as_none,
            none_values,
            ignored,
            columns,
            header,
            value_end,
            field_positions: _,
        } = section;
        self.format(format);
        self.pairs(fields);
        self.list(bodies, Self::body);
        self.tag(
            u8::from(*empty_as_none)
                + 2 * u8::from(!none_values.is_empty())
                + 4 * u8::from(!ignored.is_empty())
                + 8 * u8::from(!columns.is_empty())
                + 16 * u8::from(*header)
                + 32 * u8::from(*value_end == ValueEnd::NextKey),
        );
        for texts in [none_values, ignored, columns] {
            if !texts.is_empty() {
                self.list(texts, |encoder, text| encoder.text(text));
            }
        }
    }

    fn format(&mut self, format: &FormatEntry) {
        match format {
            FormatEntry::Json => self.tag(0),
            FormatEntry::Delimited { delimiter } => {
                self.tag(1);
                self.character(*delimiter);
            }
            FormatEntry::Regex { pattern } => {
                self.tag(2);
                self.text(pattern);
            }
            FormatEntry::Kv {
                pair_delimiter,
                key_value_delimiter,
            } => {
                self.tag(3);
                self.character(*pair_delimiter);
                self.character(*key_value_delimiter);
            }
            FormatEntry::Text => self.tag(5),
            FormatEntry::Custom { name, arguments } => {
                self.tag(4);
                self.text(name);
                self.arguments(arguments);
            }
        }
    }

    fn body(&mut self, entry: &BodyEntry) {
        let BodyEntry { path, parser } = entry;
        self.text(path);
        self.parser(parser);
    }

    fn mapper(&mut self, section: &MapperSection) {
        let MapperSection {
            schema,
            classifiers,
            rules,
            explicit_rules,
        } = section;
        self.schema_ref(schema);
        self.list(rules, Self::rule);
        self.tag(u8::from(*explicit_rules) + 2 * u8::from(!classifiers.is_empty()));
        if !classifiers.is_empty() {
            self.list(classifiers, Self::classifier);
        }
    }

    fn classifier(&mut self, entry: &ClassifierEntry) {
        let ClassifierEntry {
            source,
            via,
            fields,
            rules,
            default,
            source_positions: _,
            field_positions: _,
        } = entry;
        self.source(source);
        self.list(via, Self::op);
        self.list(fields, |encoder, name| encoder.text(name));
        self.list(rules, |encoder, rule| {
            let ClassifierRuleEntry {
                pattern,
                when,
                values,
            } = rule;
            encoder.option(pattern.as_ref(), |encoder, pattern| encoder.text(pattern));
            encoder.option(when.as_ref(), Self::condition);
            encoder.pairs(values);
        });
        self.pairs(default);
    }

    fn source(&mut self, source: &SourceEntry) {
        match source {
            SourceEntry::From(name) => {
                self.tag(0);
                self.text(name);
            }
            SourceEntry::Coalesce(names) => {
                self.tag(1);
                self.list(names, |encoder, name| encoder.text(name));
            }
            SourceEntry::Constant(value) => {
                self.tag(2);
                self.text(value);
            }
            SourceEntry::Template(template) => {
                self.tag(3);
                self.text(template);
            }
            SourceEntry::Candidates(candidates) => {
                self.tag(4);
                self.list(candidates, Self::candidate);
            }
            SourceEntry::Expression(text) => {
                self.tag(5);
                self.text(text);
            }
        }
    }

    fn candidate(&mut self, entry: &CandidateEntry) {
        let CandidateEntry {
            source,
            via,
            source_positions: _,
        } = entry;
        self.source(source);
        self.list(via, Self::op);
    }

    fn schema_ref(&mut self, reference: &SchemaRef) {
        let SchemaRef {
            name,
            version,
            position: _,
        } = reference;
        self.text(name);
        self.number(u64::from(*version));
    }

    fn rule(&mut self, entry: &RuleEntry) {
        let RuleEntry {
            target,
            source,
            fallback,
            via,
            default,
            when,
            target_position: _,
            source_positions: _,
            fallback_position: _,
        } = entry;
        self.text(target);
        let with_default = if default.is_some() { 3 } else { 0 };
        let with_when = match when {
            None => 0,
            Some(ConditionEntry::Test(test)) if test.via.is_empty() => 8,
            Some(_) => 16,
        };
        match source {
            SourceEntry::From(name) => {
                self.tag(with_when + with_default);
                self.text(name);
            }
            SourceEntry::Coalesce(names) => {
                self.tag(with_when + with_default + 1);
                self.list(names, |encoder, name| encoder.text(name));
            }
            SourceEntry::Constant(value) => {
                self.tag(with_when + with_default + 2);
                self.text(value);
            }
            SourceEntry::Template(template) => {
                self.tag(with_when + 6 + with_default / 3);
                self.text(template);
            }
            SourceEntry::Candidates(candidates) => {
                self.tag(24 + with_when / 4 + with_default / 3);
                self.list(candidates, Self::candidate);
            }
            SourceEntry::Expression(text) => {
                self.tag(32 + with_when / 4 + with_default / 3);
                self.text(text);
            }
        }
        self.option(fallback.as_ref(), |encoder, name| encoder.text(name));
        self.list(via, Self::op);
        if let Some(value) = default {
            self.text(value);
        }
        match when {
            Some(ConditionEntry::Test(test)) if test.via.is_empty() => self.field_test(test),
            Some(condition) => self.condition(condition),
            None => {}
        }
    }

    fn condition(&mut self, entry: &ConditionEntry) {
        match entry {
            ConditionEntry::Test(test) if test.via.is_empty() => {
                self.tag(0);
                self.field_test(test);
            }
            ConditionEntry::Test(test) => {
                self.tag(3);
                self.list(&test.via, Self::op);
                self.field_test(test);
            }
            ConditionEntry::All(conditions) => {
                self.tag(1);
                self.list(conditions, Self::condition);
            }
            ConditionEntry::Any(conditions) => {
                self.tag(2);
                self.list(conditions, Self::condition);
            }
            ConditionEntry::Expression(text) => {
                self.tag(4);
                self.text(text);
            }
        }
    }

    #[deny(
        clippy::wildcard_enum_match_arm,
        reason = "a new variant needs an arm of its own (#353)"
    )]
    fn field_test(&mut self, entry: &FieldTestEntry) {
        let FieldTestEntry {
            via: _,
            field,
            test,
            field_position: _,
        } = entry;
        self.text(field);
        match test {
            TestEntry::Equals(text) => {
                self.tag(0);
                self.text(text);
            }
            TestEntry::In(texts) => {
                self.tag(1);
                self.list(texts, |encoder, text| encoder.text(text));
            }
            TestEntry::Matches(pattern) => {
                self.tag(2);
                self.text(pattern);
            }
            TestEntry::Exists(expected) => {
                self.tag(3);
                self.flag(*expected);
            }
            TestEntry::Compare { comparison, number } => {
                let tag = match comparison {
                    Comparison::Greater => 4,
                    Comparison::GreaterOrEqual => 5,
                    Comparison::Less => 6,
                    Comparison::LessOrEqual => 7,
                    _ => {
                        self.text(comparison.key());
                        8
                    }
                };
                self.tag(tag);
                self.text(number);
            }
        }
    }

    fn op(&mut self, op: &OpEntry) {
        match op {
            OpEntry::Trim => self.tag(0),
            OpEntry::Split {
                separator,
                index: None,
            } => {
                self.tag(10);
                self.character(*separator);
            }
            OpEntry::Split {
                separator,
                index: Some(index),
            } => {
                self.tag(1);
                self.character(*separator);
                self.size(*index);
            }
            OpEntry::Extract { pattern } => {
                self.tag(2);
                self.text(pattern);
            }
            OpEntry::Replace { pattern, with } => {
                self.tag(12);
                self.text(pattern);
                self.text(with);
            }
            OpEntry::Lookup {
                table,
                default: None,
                keep_unmatched: false,
            } => {
                self.tag(3);
                self.pairs(table);
            }
            OpEntry::Lookup {
                table,
                default,
                keep_unmatched,
            } => {
                self.tag(8);
                self.pairs(table);
                self.option(default.as_ref(), |encoder, value| encoder.text(value));
                self.flag(*keep_unmatched);
            }
            OpEntry::Timestamp {
                formats,
                year: None,
                offset: None,
                time_zone: None,
            } => {
                self.tag(4);
                self.list(formats, |encoder, format| encoder.text(format));
            }
            OpEntry::Timestamp {
                formats,
                year,
                offset,
                time_zone: None,
            } => {
                self.tag(7);
                self.list(formats, |encoder, format| encoder.text(format));
                self.option(year.as_ref(), |encoder, year| {
                    encoder.text(&year.to_string())
                });
                self.option(offset.as_ref(), |encoder, offset| encoder.text(offset));
            }
            OpEntry::Timestamp {
                formats,
                year,
                offset,
                time_zone: Some(time_zone),
            } => {
                self.tag(11);
                self.list(formats, |encoder, format| encoder.text(format));
                self.option(year.as_ref(), |encoder, year| {
                    encoder.text(&year.to_string())
                });
                self.option(offset.as_ref(), |encoder, offset| encoder.text(offset));
                self.text(time_zone);
            }
            OpEntry::Classify { rules, default } => {
                self.tag(9);
                self.pairs(rules);
                self.option(default.as_ref(), |encoder, value| encoder.text(value));
            }
            OpEntry::EmptyAsNone => self.tag(5),
            OpEntry::Lowercase => self.tag(13),
            OpEntry::Uppercase => self.tag(14),
            OpEntry::Custom { name, arguments } => {
                self.tag(6);
                self.text(name);
                self.arguments(arguments);
            }
        }
    }

    fn resp(&mut self, section: &RespSection) {
        let RespSection { schema, strict } = section;
        self.schema_ref(schema);
        self.flag(*strict);
    }

    fn arguments(&mut self, arguments: &Arguments) {
        self.list(arguments.entries(), |encoder, (key, node)| {
            encoder.text(&key.text);
            encoder.node(node);
        });
    }

    fn node(&mut self, node: &Node) {
        match &node.value {
            NodeValue::Map(entries) => {
                self.tag(0);
                self.list(entries, |encoder, (key, node)| {
                    encoder.text(&key.text);
                    encoder.node(node);
                });
            }
            NodeValue::Sequence(items) => {
                self.tag(1);
                self.list(items, Self::node);
            }
            NodeValue::Scalar(Scalar::Plain(text)) => {
                self.tag(2);
                self.text(text);
            }
            NodeValue::Scalar(Scalar::Text(text)) => {
                self.tag(3);
                self.text(text);
            }
            NodeValue::Scalar(Scalar::Number(text)) => {
                self.tag(4);
                self.text(text);
            }
            NodeValue::Scalar(Scalar::Bool(value)) => {
                self.tag(5);
                self.flag(*value);
            }
            NodeValue::Scalar(Scalar::Null) => self.tag(6),
        }
    }
}
