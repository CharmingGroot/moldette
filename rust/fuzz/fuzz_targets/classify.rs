#![no_main]

use libfuzzer_sys::fuzz_target;
use moldette::mapper::{Classifier, ClassifierRule, MapperSpec, Rule};
use moldette::{Field, FieldRecord, OutputSchema, Type, Value};
use regex::RegexSet;

const SIZE_LIMIT: usize = 64 << 10;

// The last line is the text, and each line before it the pattern of a rule.
fuzz_target!(|data: &str| {
    let Some((patterns, text)) = data.rsplit_once('\n') else {
        return;
    };
    let patterns: Vec<&str> = patterns.lines().take(8).collect();
    let Ok(set) = RegexSet::new(&patterns) else {
        return;
    };
    let expected = set.matches(text).iter().next().map(|i| i.to_string());

    let mut record = FieldRecord::new();
    record.insert("text", text);
    // Without a cache there is no DFA, so the required texts are searched.
    for cache in [1 << 20, 0] {
        let schema = OutputSchema::builder("rules", 1)
            .field(Field::new("rule", Type::String))
            .field(Field::new("classified", Type::String))
            .build()
            .expect("valid schema");
        let rules = patterns.iter().zip(0..).map(|(p, i)| (*p, i.to_string()));
        let classifier = (patterns.iter().zip(0..))
            .map(|(p, i)| ClassifierRule::new(*p).value("classified", i.to_string()))
            .fold(Classifier::new("text", ["classified"]), Classifier::rule);
        let Ok(spec) = MapperSpec::builder(schema)
            .regex_size_limit(SIZE_LIMIT)
            .classify_cache_limit(cache)
            .classifier(classifier)
            .rule(Rule::new("rule", "text").classify(rules))
            .build()
        else {
            continue;
        };
        let mapped = spec.map(&record);
        for field in ["rule", "classified"] {
            let found = match mapped.get(field) {
                Some(Value::Str(rule)) => Some(rule.to_string()),
                _ => None,
            };
            assert_eq!(
                found, expected,
                "{field}: {patterns:?} on {text:?}, cache {cache}"
            );
        }
    }
});
