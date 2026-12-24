# Changelog

Changes of the Kotlin implementation. Its versions are separate from those of
the Rust crates, which are listed in `../rust/CHANGELOG.md`.

The modules implement the specification in `../specification/`. A release
that implements another specification version than the release before it
says so; 0.1.0 implements specification 0.9 (#197), 0.2.0 implements
specification 0.11, 0.3.0 implements specification 0.13, 0.4.0 implements
specification 0.14, 0.6.0 implements specification 0.15, 0.7.0
implements specification 0.16, 0.8.0 implements specification 0.19, and 0.9.0
implements specification 0.20.

## Unreleased

This release implements specification 0.21.

### Added

- `config`: `limits.regex_size_kib` and `LimitsSection.regexSizeKib` set the
  size limit of the patterns in KiB, so that it can be below 1 MiB. As
  `regex_size_mib`, it bounds the patterns that need backtracking (#332).
- `parser`: `Format.Text` gives the whole record without its trailing line break
  as the path `text` (#334). A `when` over `Format` or `FormatEntry` without
  `else` needs a new branch.
- `config`: the format `text`, with `FormatEntry.Text` (#334).
- `config`: the check of a configuration warns about a `timestamp` format that
  has `Z`, `UTC` or `GMT` as text and reads no offset, when the op has a
  `time_zone` or an `offset` other than UTC. The kind is
  `DiagnosticKind.UtcNameWithoutOffset` (#333). A `when` over the
  `DiagnosticKind`s without `else` needs a new branch.
- `mapper`: `hasUtcNameWithoutOffset` (#333).
- `parser`: `ParserSpec.Builder.valueEnd` with `ValueEnd.NEXT_KEY` reads a `kv`
  value without quotes up to the next key, so that it may contain the pair
  delimiter (#330).
- `config`: the key `value_end` of a `kv` parser, `pair_delimiter` by default
  or `next_key`, with `ParserSection.valueEnd` and
  `LoadErrorKind.UnknownValueEnd` (#330). A `when` over the `LoadErrorKind`s
  without `else` needs a new branch.
- `mapper`: `Rule.candidates` with `Candidate` tries several sources, each with
  its own ops, and takes the first that gives a value (#331).
- `config`: the key `candidates` of a rule, in place of `from`, `coalesce`,
  `constant` and `template`, with `SourceEntry.Candidates` and
  `CandidateEntry`. The lineage has `LineageSource.Candidates` with a
  `LineageCandidate` for each (#331). A `when` over the `SourceEntry`s or the
  `LineageSource`s without `else` needs a new branch.
- `core`: `EmptiedField`, the name of an emptied field or item and what gave
  no value for its text: the name of an op, `type` or `max_items` (#157).
- `spec`: `emptied_by` in the JSON of a response, after the list of the
  emptied fields. A response without emptied fields does not change (#157).

### Changed

- `config`: `text` is the name of a built-in format, so `Registry.format`
  rejects a format of a program with this name (#334).
- `core`: `Mapped.emptied`, `Response.Emptied.fields` and
  `Response.MissingRequired.emptied` are lists of `EmptiedField`, where they
  had names, and `Mapped.markEmptied` takes the cause as its second argument
  (#157).
- `mapper`: an `extract` pattern without exactly one capture group is rejected
  with the reason. The error is `SpecException.InvalidPattern` with the new
  `PatternErrorKind.CAPTURE_GROUPS`, where it was
  `SpecException.InvalidArgument` (#335). A `when` that lists the
  `PatternErrorKind`s without `else` needs a new branch.

## 0.9.0 (2026-12-23)

This release implements specification 0.20.

### Added

- `config`: `Config.check` warns about rules of a `classify` op or a
  classifier that never apply: one with the pattern of an earlier rule that
  has no `when` or the same one, and the rules with a pattern after one that
  matches every text, such as `disk|` (#324). `DiagnosticKind.RepeatedRule`
  and `DiagnosticKind.RuleForEveryText` are new, so a `when` that lists the
  `DiagnosticKind`s without `else` needs new branches. `regex` adds
  `RustRegex.matchesEveryText`.

## 0.8.0 (2026-12-23)

This release implements specification 0.19.

### Added

- The `when` of a rule takes `all` and `any` with a list of conditions, which
  nest, the tests `gt`, `gte`, `lt` and `lte` with a number, and `via` with ops
  applied to the text before the test (#318). `mapper` adds
  `Condition.compare`, `all`, `any` and `withOps`, `Comparison`, `Ops` and
  `Rule.withOps`. The methods of `Rule` that add an op are inherited from
  `OpMethods`, so code compiled against 0.7.0 has to be compiled again.
- The mapper section takes `classifiers`. Each reads one text, finds the first
  of its rules whose `pattern` matches and whose `when` holds, and gives the
  values of that rule as several fields, which the rules of the mapper read
  like parser fields (#320). `mapper` adds `Classifier`, `ClassifierRule` and
  `MapperSpec.Builder.classifier`, `core` adds `ExplainClassifier`, and
  `config` adds `ClassifierEntry`, `ClassifierRuleEntry`, `LineageClassifier`
  and two findings of the checks between sections, so a `when` that lists the
  `DiagnosticKind`s without `else` needs new branches.

### Changed

- `config`: `ConditionEntry` and `LineageCondition` are sealed interfaces with
  `Test`, `All` and `Any`, and `TestEntry.Compare` and `ValueKind.NUMBER` are
  new, so a `when` that lists them without `else` needs new branches.
  Configurations of 0.7.0 keep their results and digest (#318).
- `core`: `ExplainCondition` has the position of its rule and the steps of its
  ops, and `ExplainField.conditions` lists each test made (#318).
- `config`: a `LoadException` for an error a layer builder returns while a YAML
  configuration is built has the line and column of the node at its key path,
  such as a `target` that is not in the schema or a path that is not valid. A
  hint now follows the position in the message (#314).

### Fixed

- `config`: the position of an empty item that another item of the same
  sequence follows is that of the Rust implementation (#318).

## 0.7.0 (2026-12-22)

This release implements specification 0.16.

### Added

- A rule takes a condition, the key `when` of a configuration: a parser field
  and one test, `equals`, `in`, `matches` or `exists`. The rule applies only to
  a record for which the condition holds. A field can have several rules, and
  the first that applies fills it; when none applies, the field has no value
  and is not emptied. `mapper` adds `Condition` and ``Rule.`when` ``, and
  `config` adds `RuleEntry.condition`, `ConditionEntry` and `TestEntry` (#309).
- `config`: `Config.check` reports the field of a `when` that the parser does
  not output as `DiagnosticKind.UnknownSourceField`, counts it as read, and
  rejects a test on the text of a parser field whose path has `-` as
  `DiagnosticKind.ListSourceInCondition`. A `when` that lists every
  `DiagnosticKind` without `else` needs a branch for the new kind to compile.
  The lineage has one `LineageField` for each rule of a field, with
  `LineageField.condition`.
- `core`: `ExplainField.conditions` lists the condition of each rule tried for
  a field, as `ExplainCondition`. The JSON form of `spec` writes them as the
  member `conditions` of a field that has any.

### Changed

- `SpecException.DuplicateRule` is thrown for a rule that follows a rule
  without a condition for the same field, and its message says so. Two rules
  for one field were rejected before in every case.

## 0.6.0 (2026-12-19)

This release implements specification 0.15.

### Added

- `config`: `Config.check` warns about a `timestamp` format in which a branch
  reads the last two digits of a year without the century or the full year
  of the same calendar, as `DiagnosticKind.YearWithoutCentury` with the key
  path of the format. The configuration still builds and no output changes.
  A `when` that lists every `DiagnosticKind` without `else` needs a branch
  for the new kind to compile (#289).
- `mapper`: `hasYearWithoutCentury`, which tells whether a format has such a
  branch (#289).

### Fixed

- `mapper`: a year that a `timestamp` format reads as `[year repr:century]`
  and `[year repr:last_two]` is kept. `year` and the reference time replaced
  it, as in the Rust implementation. Specification 0.15 states the rule
  (#289).
- `moldette`: a line as long as the record limit is read when a chunk ends
  between its carriage return and its line feed, and when the input ends with
  the carriage return, as in the Rust implementation. Specification 0.15
  states the rule (#292).

## 0.5.0 (2026-12-18)

### Added

- `regex`: `OnePassMatcher` and `RustRegex.onePass`. For a pattern anchored at
  both ends in which the next character decides every branch, the matcher
  finds the match and its capture groups in one scan (#181).

### Changed

- `parser`: the `regex` format runs such patterns on `OnePassMatcher` instead
  of RE2/J, which runs its NFA twice for a match with capture groups. Parsing a
  1 MiB batch of the access log benchmark takes 8.9 ms instead of 131 ms
  (#181).

## 0.4.0 (2026-12-18)

This release implements specification 0.14.

### Added

- `config`: the key `limits.backtrack_steps`. Above 0, it allows look-around,
  backreferences, atomic groups and possessive repetitions in the `regex`
  format and in `extract`, `replace` and `classify`, and bounds the steps they
  take. `regex_size_mib` bounds the size of such patterns (#196).
- `regex`: `BacktrackRegex`, `BacktrackMatcher` and `BacktrackLimits`;
  `parser` and `mapper`: `backtrackSteps` and `regexSizeLimit` on the builders
  of `ParserSpec` and `MapperSpec` (#196).

## 0.3.0 (2026-12-17)

This release implements specification 0.13. It includes the changes of
specification 0.12, which no Kotlin release implemented on its own.

### Added

- `spec`: `JsonResponse.record` adds the number of the record to a response
  other than `ok` (#250).
- `parser`: `ParserSpec.Builder.ignored`; `config`: the key `ignored` of a
  `json` or `kv` parser section, which is checked and part of the digest. No
  Kotlin module reports unknown fields (#252).
- `config`: the keys `columns` and `header` of a `delimited` parser section;
  `parser`: `ParserSpec.Builder.columns` and `header`, `ParserSpec.hasHeader`
  and `checkHeader` with `HeaderResult`; `moldette`: `Pipeline.hasHeader` and
  `checkHeader`. The caller gives the first record to `checkHeader` (#125).

### Changed

- `config`: an invalid path shows the notation of the paths of its format, and
  an unknown field type the types there are (#260).
- `core`: `Response.MissingRequired` has `emptied`, the fields whose text was
  rejected, besides `fields` (#250).
- `spec`: a `missing_required` response has `emptied` after `fields` (#250).

## 0.2.0 (2026-12-16)

This release implements specification 0.11. It includes the changes of
specification 0.10, which no Kotlin release implemented on its own.

### Added

- `config`: the top-level `limits` section is read and kept in the model and
  the digest. RE2/J has no matching cache, so the limits are not applied
  (#193).
- `core`: `SpecException.InvalidPattern` and `PatternErrorKind`;
  `RegexSyntaxException` has the kind of the error, and patterns RE2/J cannot
  express are of the kind `LIMIT` (#194). The backreferences `\1`, `\k<name>`,
  `\k'name'`, `\k{name}` and `\g1` are of the kind `BACKREFERENCE` (#221).
- `moldette`: `FramerBuilder.invalidBytes` with `InvalidBytes.REPLACE`, which
  replaces each invalid sequence with U+FFFD instead of stopping, and
  `Framer.replacements`, the number of sequences replaced so far (#195).
- `moldette`: `FramerBuilder.encoding`, which decodes the input in an
  encoding of the WHATWG Encoding Standard other than `replacement`, with the
  decoders of the standard and the indexes of
  `../specification/reference-cases/encoding`. An invalid sequence
  of another encoding is `FrameErrorKind.InvalidEncoding` (#195, #207).
- `mapper`: `TimestampDefaults.timeZone` reads a text without an offset in an
  IANA time zone, with the time zone database of the JDK; `config` reads the
  `time_zone` key of the `timestamp` op (#208).
- `regex`: `RustRegex.canMatchEmpty`; `mapper`: `Rule.replace`; `config`: the
  `replace` op (#209).
- `core`: `parseTemplate`, `templateFields`, `TemplatePiece` and
  `ExplainSource.Template`; `mapper`: `Rule.template`; `config`: the rule key
  `template`, `SourceEntry.Template`, `LineageSource.Template` and
  `DiagnosticKind.ListSourceInTemplate`; `spec`: the explain source
  `{"template": ...}` (#209).
- `mapper`: `Rule.lowercase` and `Rule.uppercase` with the case mappings of
  `../specification/reference-cases/unicode/case.tsv`; `config`: the
  `lowercase` and `uppercase` ops (#209).
- `moldette`: `Pipeline.processIter` gives a `Sequence` of the responses of
  raw records in input order, as `processWith` gives them, and reuses one set
  of regex matchers for all records of an iteration (#223).

### Changed

- `config`: `replace`, `lowercase` and `uppercase` are built-in ops, so
  `Registry.op` rejects an op of those names (#209).
- `parser`, `mapper`, `moldette`: a rejected regular expression is
  `SpecException.InvalidPattern` instead of `SpecException.InvalidArgument`,
  and a repetition applied to a repetition without a group, such as `a++`, is
  rejected (#194).
- `regex` depends on `core`.
- `moldette`: `FramerBuilder` holds how a stream is split and decoded, and
  `build()` gives a `Framer` for each stream; `Framer.lines`, `json` and
  `multiline` moved to `FramerBuilder` (#195).
- `moldette`: a framer decodes its input as UTF-8 before splitting it, and
  stops at the first invalid sequence instead of at the end of the record that
  holds it. A byte order mark at the start of the input is dropped (#195,
  #207).
- `moldette`: `Pipeline.processBatch` and `processBatchWith` reuse their
  regex matchers across the batch. The regex parser and the `extract` op reset
  a matcher instead of creating one for each record (#223).

## 0.1.0 (2026-12-07)

The first release. The modules target Java 17 and are published to Maven
Central as `io.github.charminggroot:moldette-<module>`, the facade as
`io.github.charminggroot:moldette` (#158).

### Added

- `moldette`: `Pipeline` and `MissingSectionException`, and the `framing`
  package with `Framer` for line, multi-line and JSON records, ported from the
  `moldette` crate. The conformance cases run in Kotlin (#158).
- `config`: `Config`, `Specs`, `Registry`, `Arguments`, `Report`, `Lineage`
  and the configuration model, ported from `moldette-config`: YAML read with
  snakeyaml-engine and JSON with jackson-core into the same model, the same
  load errors with key paths and positions, the check, the lineage and the
  same `sha256:` digest (#158).
- `spec`: `JsonResponse`, `JsonValue` and `JsonExplain`, ported from the
  `json` module of `moldette-spec`, which write the same JSON text as serde_json
  (#158).
- `core`: `Timestamp.parseRfc3339`, the `parse` function of the `rfc3339`
  module of `moldette-spec`, shared with the mapper (#158).
- `parser`: `ParserSpec`, `Format`, `Parser` and `ParseResult`, ported from
  `moldette-parser` without the `tracing` feature: the `json`, `delimited`,
  `regex` and `kv` formats, custom formats, bodies, `emptyAsNone` and
  `noneValues`. JSON records are read with jackson-core (#158).
- `mapper`: `MapperSpec`, `Rule`, `Op`, `Unmatched` and `TimestampDefaults`,
  ported from `moldette-mapper` without the `tracing` feature: the
  `timestamp` op with the version 2 format descriptions of the `time` crate,
  sources, fallbacks and defaults, the ops `trim`, `split`, `splitAll`,
  `extract`, `lookup`, `classify` and `emptyAsNone`, custom ops, list fields
  and explain (#158).
- `regex` (no Rust counterpart): patterns in the syntax of the Rust `regex`
  crate, parsed as `regex-syntax` 0.8.11 parses them and compiled to RE2/J
  patterns that match the same text, with the Unicode 16.0 tables of
  `regex-syntax`. Constructs RE2/J cannot express, such as a Unicode word
  boundary, are rejected (#158).
- `core`: the contract types of the layers, ported from `moldette-core`:
  `Value`, `Timestamp`, `Context`, `FieldRecord`, `Mapped`, `Response`,
  `Malformed`, `StatusCounts`, `OutputSchema`, `Field`, `Type`, the `Explain`
  types, `SpecException` and `validateFieldNames` (#158).
- `resp`: `RespSpec`, which checks a `Mapped` record against an output schema
  and returns a `Response`, ported from `moldette-resp` without its `tracing`
  feature (#158).
