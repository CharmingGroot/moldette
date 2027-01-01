# Changelog

All crates of the workspace share one version. Each release lists its changes
per crate, with the issue or pull request that holds the details.

## Compatibility

moldette is at version 0.x. `../docs/COMPATIBILITY.md` says what stays the same
from version 1.0.

The crates implement the specification in `../specification/`. A release
that implements another specification version than the release before it
says so; 0.9.0 and 0.9.1 implement specification 0.9 (#197), 0.10.0
implements specification 0.10, 0.11.0 and 0.12.0 implement
specification 0.11, 0.13.0 and 0.14.0 implement specification 0.12,
0.15.0 implements specification 0.13, 0.16.0 and 0.16.1 implement
specification 0.14, 0.17.0 implements specification 0.15, 0.18.0 implements
specification 0.16, 0.19.0 implements specification 0.19, 0.20.0
implements specification 0.20, 0.21.0 implements specification 0.21,
0.22.0 implements specification 0.22, 0.23.0 and 0.24.0 implement
specification 0.23, 0.25.0 and 0.26.0 implement specification 0.24,
0.27.0 implements specification 0.25, and 0.28.0 and 0.29.0 implement
specification 0.26.

- A minor release (0.5 to 0.6) may change the public Rust API, the
  configuration format, the output of the `moldette` command and the HTTP
  interface of `moldette-sidecar`. Each such change is listed under
  "Changed" or "Removed".
- A patch release (0.6.0 to 0.6.1) changes none of them. It fixes defects and
  updates dependencies.
- The minimum supported Rust version, 1.88, is raised only in a minor release
  (#78).

## Unreleased

## 0.29.0 (2027-01-01)

This release implements specification 0.26.

### Changed

- `moldette-mapper`: leading ops that several sources of rules, tests of
  conditions or classifiers have in common on the same source run once for a
  record. `trim`, `split` and `empty_as_none` are not shared on their own,
  and a custom op runs as often as before. Results do not change (#376).

## 0.28.0 (2026-12-30)

This release implements specification 0.26.

### Added

- `moldette-mapper`: the functions `min(a, b, ...)`, `max(a, b, ...)`,
  `abs(a)` and `pow(base, exponent)` in expressions (#373). `min` and `max`
  give an `int` for `int` arguments, or else a `float`, and `pow` a `float`.
  `pow` gives the same double on every platform, for which `moldette-expr`
  depends on `libm`.

## 0.27.0 (2026-12-28)

This release implements specification 0.25.

### Changed

- `moldette-parser`: spaces and tabs around a key of a `kv` record are not part
  of the key, so `id=A-1, status=paid` has the key `status`, where it had
  ` status`. They are also skipped around the quotes of a value: with them
  before the quote the value was read as one without quotes, and with them
  after it the record was `malformed`. A path that starts or ends with a space
  or a tab is rejected, and a record such as `id= "A-1" x`, or with only blanks
  as a key as in `id=A-1, =2`, is now `malformed`, as `id="A-1" x` and
  `id=A-1,=2` are (#367).

## 0.26.0 (2026-12-28)

This release implements specification 0.24.

### Changed

- Expressions, in `expr` and in a `when` written as a text, are no longer
  experimental. `COMPATIBILITY.md` covers them as it does the rest of a
  configuration (#341).

## 0.25.0 (2026-12-28)

This release implements specification 0.24.

### Added

- `moldette-mapper`: the functions `floor` and `ceil` in expressions, which
  give an `int` (#358).
- `moldette-mapper`: the function `seconds_between(from, to)` in expressions,
  the seconds from one timestamp to another as a `float` (#359).
- `moldette-config`: the check warns about `exists` of a field of a `delimited`
  format without `empty_as_none` or `none_values`, as it holds for an empty
  column (`DiagnosticKind::ExistsOfEmptyColumn`, #360).

### Changed

- `moldette-mapper`: `round(a)` in an expression gives an `int`, where it gave
  a `float`, so `string(round(a))` is `93` and no longer `93.0`, and a value
  out of the range of `int` has no result. `round(a, 0)` gives the `float`
  (#358).

## 0.24.0 (2026-12-27)

This release implements specification 0.23.

### Changed

- `moldette-core`: `Type` and `Value` are `#[non_exhaustive]`, so a `match` on
  one needs a `_` arm and a new field type no longer breaks it.
  `Comparison` of `moldette-mapper` and `ExpectedValue` of `moldette-config`
  are as well (#353).
- `moldette-core`: `Response::MissingRequired` holds a `MissingRequired` in
  place of the fields `fields` and `emptied`, which are now read with methods of
  these names (#353).
- `moldette-mapper`: `has_year_without_century` and
  `has_utc_name_without_offset` are helpers of `moldette-config`. They are
  hidden from the documentation and can change in any release (#353).
- The crates require the same version of each other, so that crates of two
  releases are never built together (#353).

## 0.23.0 (2026-12-25)

This release implements specification 0.23.

### Changed

- `moldette`: the types of `moldette-core` that a program needs are exported
  by name. Twelve helpers of the other crates, such as `parse_template` and
  `BacktrackRegex`, are no longer exported. `moldette-core` still has them,
  hidden from its documentation, and they can change in any release (#353).
- `moldette-parser`: spaces and tabs around the quotes of a `delimited` column
  are skipped, so `1, "a,b", 7` has three columns. It had four, with ` "a` and
  `b"`. A column such as ` "a" b`, which was a text without quotes, now makes
  the record `malformed`, as `"a" b` did (#350).
- `moldette-expr`: a chain of `&&`, or of `||`, is one level deep however long
  it is, so an expression can join more than 62 conditions. The limit of 1,000
  nodes is as before (#341).
- `moldette-mapper`: a part that several expressions of a configuration have
  in common, such as a pattern on the same field, is computed once for a
  record. Results do not change (#341).
- `moldette-expr`: `Expression::evaluate` and `Expression::holds` take an
  optional `Memo` with these results, `share_parts` finds the common parts, and
  `Environment::call` takes a text that may be borrowed (#341).

## 0.22.0 (2026-12-24)

This release implements specification 0.22.

### Added

- `moldette-expr`: a new crate with the expression language, which
  `moldette-mapper` runs. Expressions are experimental: a minor release may
  change what one means (#341).
- `moldette-mapper`: `Rule::expression` gives the value of a field from an
  expression such as `float(price) * int(quantity)`, and
  `Condition::expression` tests one. Types are checked when the specification
  is built (#341).
- `moldette-config`: the key `expr` of a rule, in place of `from`, `coalesce`,
  `constant`, `template` and `candidates`, and a `when` written as a text, also
  inside `all` and `any` and in the rules of a classifier. The model has
  `SourceEntry::Expression` and `ConditionEntry::Expression`, and the lineage
  `LineageSource::Expression` and `LineageCondition::Expression` with a
  `LineageExpression` (#341).
- `moldette-config`: `moldette check` and the report of a built configuration
  give an error for an expression that reads the text of a list, with
  `DiagnosticKind::ListSourceInExpression`, and a warning for `price ?? amount`
  in a field that is not a `string`, with `DiagnosticKind::FieldBeforeFallback`.
  The findings about `timestamp` formats cover those in expressions (#341).
- `moldette-core`: `SpecError::InvalidExpression` with `ExpressionError` and
  `ExpressionErrorKind`, `ExplainSource::Expression`,
  `ExplainCondition::with_expression`, `expression` and `reads`, and `Display`
  for `Type` (#341).
- `moldette-spec` and `moldette-cli`: the explain record and the lineage show
  an expression as `{"expr": "..."}` with the fields it reads (#341).

### Changed

- `moldette-core`: `ExplainCondition::field` returns an `Option`, `None` for an
  expression, and `ExplainCondition` no longer implements `Eq` (#341).
- `moldette-config`: a `when` that is a text is read as an expression. It was
  rejected with `expected a map` before (#341).

## 0.21.0 (2026-12-24)

This release implements specification 0.21.

### Added

- `moldette-config`: `limits.regex_size_kib` and `LimitsSection::regex_size_kib`
  set the size limit of the patterns in KiB, so that it can be below 1 MiB. It
  is not given together with `regex_size_mib` (#332).
- `moldette-parser`: `Format::Text` gives the whole record without its trailing
  line break as the path `text` (#334).
- `moldette-config`: the format `text`, with `FormatEntry::Text` (#334).
- `moldette-config`: `moldette check` and the report of a built configuration
  warn about a `timestamp` format that has `Z`, `UTC` or `GMT` as text and
  reads no offset, when the op has a `time_zone` or an `offset` other than
  UTC. The kind is `DiagnosticKind::UtcNameWithoutOffset` (#333).
- `moldette-mapper`: `has_utc_name_without_offset` (#333).
- `moldette-parser`: `ParserSpecBuilder::value_end` with `ValueEnd::NextKey`
  reads a `kv` value without quotes up to the next key, so that it may contain
  the pair delimiter (#330).
- `moldette-config`: the key `value_end` of a `kv` parser, `pair_delimiter` by
  default or `next_key`, with `ParserSection::value_end` and
  `LoadErrorKind::UnknownValueEnd` (#330).
- `moldette-mapper`: `Rule::candidates` with `Candidate` tries several sources,
  each with its own ops, and takes the first that gives a value (#331).
- `moldette-config`: the key `candidates` of a rule, in place of `from`,
  `coalesce`, `constant` and `template`, with `SourceEntry::Candidates` and
  `CandidateEntry`. The lineage has `LineageSource::Candidates` with a
  `LineageCandidate` for each (#331).
- `moldette-cli`: the lineage that `moldette check` prints has the source of
  such a rule as `{"candidates": [{"source", "reads", "ops"}]}` (#331).
- `moldette-core`: `EmptiedField`, the name of an emptied field or item and
  what gave no value for its text: the name of an op, `type` or `max_items`
  (#157).
- `moldette-spec`: `emptied_by` in the JSON of a response, after the list of
  the emptied fields, such as `"emptied_by":{"total":"type"}`. A response
  without emptied fields does not change (#157).

### Changed

- `moldette-config`: `text` is the name of a built-in format, so
  `Registry::format` rejects a format of a program with this name (#334).
- `moldette-core`: `Mapped::emptied` gives `EmptiedField`s, `Mapped::mark_emptied`
  takes the cause as its second argument, and `Response::Emptied` and `emptied`
  of `Response::MissingRequired` hold `EmptiedField`s, where all of them had
  names (#157).
- An `extract` pattern without exactly one capture group is rejected with the
  reason, ``needs exactly one capture group; `(?:...)` groups without
  capturing``. The error is `SpecError::InvalidPattern` with the new
  `PatternErrorKind::CaptureGroups`, where it was `SpecError::InvalidArgument`
  (#335).

## 0.20.0 (2026-12-23)

This release implements specification 0.20.

### Added

- The configuration check warns about rules of a `classify` op or a classifier
  that never apply: one with the pattern of an earlier rule that has no `when`
  or the same one, and the rules with a pattern after one that matches every
  text, such as `disk|`. The warnings have the line and column of the rule in a
  YAML configuration, and the configuration is built as before (#324).
  `moldette-config` adds `DiagnosticKind::RepeatedRule` and
  `DiagnosticKind::RuleForEveryText`, and `moldette-core` adds
  `matches_every_text`.
- `moldette test <config> <examples>` processes the example records of a file
  and compares each response with the status and the field values expected of
  it. It prints what differs and the classifier rules that applied to no
  example, and exits with status 3 when an example fails, or with
  `--require-all-rules` when a rule has no example (#326). `moldette-config`
  adds `Examples`, `ExampleEntry`, `ExpectedStatus`, `ExpectedValue` and
  `LoadErrorKind::UnknownStatus`, which read the file.

## 0.19.0 (2026-12-23)

This release implements specification 0.19.

### Added

- The `when` of a rule takes `all` and `any` with a list of conditions, which
  nest, the tests `gt`, `gte`, `lt` and `lte` with a number, and `via` with ops
  applied to the text before the test (#318). `moldette-mapper` adds
  `Condition::compare`, `all`, `any` and `with_ops`, `Comparison`, `Ops` and
  `Rule::with_ops`.
- The mapper section takes `classifiers`. Each reads one text, finds the first
  of its rules whose `pattern` matches and whose `when` holds, and gives the
  values of that rule as several fields, which the rules of the mapper read
  like parser fields (#320). `moldette-mapper` adds `Classifier`,
  `ClassifierRule` and `MapperSpecBuilder::classifier`, `moldette-core` adds
  `ExplainClassifier`, and `moldette-config` adds `ClassifierEntry`,
  `ClassifierRuleEntry`, `LineageClassifier` and two findings of the checks
  between sections.
- `moldette explain` and the lineage of `moldette check` write `classifiers`
  when the mapper has any, and the lineage names the `classifier` of a field
  that one gives (#320).

### Changed

- `moldette-config`: `ConditionEntry` and `LineageCondition` are enums of
  `Test`, `All` and `Any`, with `FieldTestEntry` and `LineageTest` for a test.
  A `when` without `field` is reported as missing one of `field`, `all` and
  `any`. Configurations of 0.18.0 keep their results and digest (#318).
- `moldette-core`: `ExplainCondition` has the position of its rule and the
  steps of its ops, and `ExplainField::conditions` lists each test made. The
  JSON form adds `rule`, and `steps` when there are any. `moldette check`
  adds `ops` to the condition of a lineage field (#318).
- `moldette-mapper`: `classify` takes thousands of rules. It drops its lazy DFA
  when the patterns have too many states for it, and then tries only the rules
  whose fixed texts are in the record. `regex_size_mib` limits each pattern,
  and together only the patterns without a fixed text, so more configurations
  build. The results are the same (#316).
- `moldette-core` adds `required_texts` and `fold_letters` (#316).
- `moldette-config`: an error a layer builder returns while a YAML
  configuration is built has the line and column of the node at its key path,
  such as a `target` that is not in the schema or a path that is not valid. It
  has none when a program changed the `Config` after reading it, and none for
  JSON. A hint now follows the position in the message (#314).

### Fixed

- `moldette`: `--help` and `-h` after a command print the usage, and an unknown
  or repeated option is an error that names it, with exit status 2. `--help`
  and an unknown option were read as the name of a file.

## 0.18.0 (2026-12-22)

This release implements specification 0.16.

### Added

- A rule takes a condition, the key `when` of a configuration: a parser field
  and one test, `equals`, `in`, `matches` or `exists`. The rule applies only to
  a record for which the condition holds. A field can have several rules, and
  the first that applies fills it; when none applies, the field has no value
  and is not emptied. `moldette-mapper` adds `Condition` and `Rule::when`, and
  `moldette-config` adds `RuleEntry::when`, `ConditionEntry` and `TestEntry`
  (#309).
- `moldette-config`: `Config::check` reports the field of a `when` that the
  parser does not output as `DiagnosticKind::UnknownSourceField`, counts it as
  read, and rejects a test on the text of a parser field whose path has `-` as
  `DiagnosticKind::ListSourceInCondition`. The lineage has one `LineageField`
  for each rule of a field, with `LineageField::when`.
- `moldette-core`: `ExplainField::conditions` lists the condition of each rule
  tried for a field, as `ExplainCondition`. The JSON form of `moldette-spec`
  writes them as the member `conditions` of a field that has any, and
  `moldette check` writes the member `when` of each lineage field.

### Changed

- `SpecError::DuplicateRule` is returned for a rule that follows a rule without
  a condition for the same field, and its message says so. Two rules for one
  field were rejected before in every case.

## 0.17.0 (2026-12-19)

This release implements specification 0.15.

### Added

- `moldette-config`: `Config::check` warns about a `timestamp` format in which
  a branch reads the last two digits of a year without the century or the
  full year of the same calendar, as `DiagnosticKind::YearWithoutCentury`
  with the key path of the format. Such digits give no year, so the text takes
  `year` or the reference time, or gives no value. The configuration still
  builds and no output changes (#289).
- `moldette-mapper`: `has_year_without_century`, which tells whether a format
  has such a branch (#289).
- An example, `examples/reader-rows`, for a program that reads CSV files with
  its own reader and gives the rows to the mapper and resp layers (#290).

### Fixed

- `moldette-mapper`: a year that a `timestamp` format reads as
  `[year repr:century]` and `[year repr:last_two]` is kept. `year` and the
  reference time replaced it, so that `2026-11-07` became 1999-11-07 with
  `year: 1999`, and 29 February of a leap year gave no value next to a year
  that is not one. Specification 0.15 states the rule (#289).
- `moldette`: with the `framing` feature, a line as long as the record limit
  is read when a chunk ends between its carriage return and its line feed, and
  when the input ends with the carriage return. The unfinished line was
  measured with the carriage return, so the same input failed as too long in
  one split and not in another. Text one byte over the limit that ends with a
  carriage return before an invalid sequence now fails as not valid.
  Specification 0.15 states the rule (#292).

## 0.16.1 (2026-12-18)

The crates are the same as in 0.16.0.

### Fixed

- The container image of `moldette-sidecar` is built again. There is no image
  of 0.16.0, as its build left out a directory of the workspace (#276).

## 0.16.0 (2026-12-17)

This release implements specification 0.14.

### Added

- `moldette-config`: the key `limits.backtrack_steps`. Above 0, it allows
  look-around, backreferences, atomic groups and possessive repetitions in the
  `regex` format and in `extract`, `replace` and `classify`, and bounds the
  steps they take. Such patterns are still rejected without it, and all other
  patterns are matched in linear time as before. A long search remembers where
  it failed, so that a pattern without backreferences takes steps about in
  proportion to the length of the text (#196).
- `moldette-parser` and `moldette-mapper`: `backtrack_steps` on the builders of
  `ParserSpec` and `MapperSpec`; `moldette-core`: `BacktrackRegex`, `Spans`,
  `StepLimitError`, `RegexLimits::backtrack_steps` and
  `RegexLimits::backtracking` (#196).
- `moldette-cli`: `--report-fields` makes `run` and `explain` list, after the
  status counts, each field of the output schema with the number of `ok`
  records that have a value for it. It is off by default (#271).

## 0.15.0 (2026-12-16)

This release implements specification 0.13.

### Added

- `moldette-config`: the keys `columns` and `header` of a `delimited` parser
  section. `columns` names the columns, which paths then use instead of
  indexes, and `header: true` marks the first record of an input as a header
  (#125).
- `moldette-cli` and `moldette-sidecar`: a header gives no response and is
  compared with `columns` before any record is processed. A difference is an
  error at record 1; the command warns about columns after the named ones
  (#125).
- `moldette-parser`: `ParserSpecBuilder::columns` and `header`,
  `ParserSpec::has_header` and `check_header`; `moldette`:
  `Pipeline::has_header` and `check_header` (#125).

## 0.14.0 (2026-12-16)

This release implements specification 0.12, as 0.13.0 does.

### Added

- `moldette-parser`: `ParserSpec::format` (#260).

### Changed

- `moldette-parser`: the reason of a `malformed` `json` record tells an empty
  record, a JSON value other than an object and invalid JSON apart (#260).
- `moldette-config`: an invalid path shows the notation of the paths of its
  format, and an unknown field type the types there are (#260).
- `moldette-cli`: `run` and `explain` point to `--records json` when a `json`
  input that is read by lines starts with an array (#260).

## 0.13.0 (2026-12-16)

This release implements specification 0.12.

### Added

- `moldette-spec`: `JsonResponse::record` adds the number of the record to a
  response other than `ok` (#250).
- `moldette-cli`: `--require-ok` makes `run` and `explain` exit with status 3
  when a response is not `ok`. The output and the status counts are the same
  (#251).
- `moldette-cli`: `--report-unknown` makes `run` and `explain` list, after the
  status counts, the fields of `json` and `kv` records that the configuration
  does not name, with the number of records that have them and the first of
  those records (#252).
- `moldette-config`: the key `ignored` of a `json` or `kv` parser section names
  the fields that `--report-unknown` leaves out (#252).
- `moldette-parser`: `ParserSpecBuilder::ignored` and
  `ParserSpec::unknown_fields`; `moldette`: `Pipeline::unknown_fields` (#252).

### Changed

- `moldette-core`: `Response::MissingRequired` has the fields `fields` and
  `emptied` instead of one list. `emptied` names the fields whose text was
  rejected, so a required field in both lists held text that does not convert
  (#250).
- `moldette-spec`: a `missing_required` response has `emptied` after `fields`
  (#250).
- `moldette-cli` and `moldette-sidecar`: each response other than `ok` ends
  with `record`, the number of its record in the input file or the request
  body, counted from 1 (#250).

## 0.12.0 (2026-12-16)

This release implements specification 0.11, as 0.11.0 does.

### Added

- `moldette`: `Pipeline::process_iter` processes raw records in input order
  as `process_with` does and reuses one set of parse and map buffers for all
  of them (#223).
- `moldette-core`: `FieldRecord::clear` removes every text and list and keeps
  the allocated capacity (#223).

### Changed

- `moldette`: `Pipeline::process_batch` and `process_batch_with` reuse their
  buffers across the batch. A regex record takes one allocation instead of
  five (#223).
- `moldette-cli` and `moldette-sidecar`: each batch is processed with
  `Pipeline::process_iter` (#223).
- `moldette-mapper`: the map methods run the ops of a rule on a borrow of an
  owned record value and copy only the result. A record whose owned field is
  read by five `extract` rules takes 11 allocations instead of 16 (#235).
- `moldette-parser`: the `json` format reads a path below a nested object or
  array in the same pass as the record instead of parsing that value again.
  A record of the order benchmark takes one allocation instead of 3.75 on
  average, and the count no longer grows with the nesting depth (#236).
- `moldette-mapper` and `moldette-config`: when the patterns of a `classify`
  op exceed the size limit together, the error names the first rule that
  takes them over it, as `classify.rules[N].pattern`, and its key path points
  at that rule. It named no pattern before (#220).

### Fixed

- `moldette-core`: `check_pattern` reports `\k<name>`, `\k'name'`, `\k{name}`
  and `\g1` as `PatternErrorKind::Backreference` instead of `Syntax` (#221).

## 0.11.0 (2026-12-12)

This release implements specification 0.11.

### Added

- `moldette`: `FramerBuilder::invalid_bytes` with `InvalidBytes::Replace`,
  which replaces each invalid sequence with U+FFFD instead of stopping, and
  `Framer::replacements`, the number of sequences replaced so far (#195).
- `moldette`: `FramerBuilder::encoding` behind the `encoding` feature, which
  decodes the input in an encoding of the WHATWG Encoding Standard other than
  `replacement`, given by its label, with `encoding_rs`. An invalid
  sequence of another encoding is `FrameErrorKind::InvalidEncoding` (#195,
  #207).
- `moldette-cli`: `--encoding <label>` reads the input in that encoding, and
  `--invalid-bytes replace` replaces invalid sequences with U+FFFD and adds
  the number replaced to the status counts (#195).
- `moldette-sidecar`: `--encoding [<name>=]<label>` and
  `--invalid-bytes [<name>=]<error|replace>`, with the entry keys `encoding`
  and `invalid_bytes` of the configuration source, and the metric
  `moldette_invalid_sequences_replaced_total` (#195).
- `moldette-mapper`: `TimestampDefaults::time_zone` behind the `time-zone`
  feature reads a text without an offset in an IANA time zone, with the
  database bundled by `jiff`. A local time that occurs twice reads the
  earlier offset, and a skipped one moves forward by the gap (#208).
- `moldette-config`: the `time_zone` key of the `timestamp` op (#208).
- `moldette-core`: `can_match_empty`, whether a pattern can match the empty
  text, decided on its syntax (#209).
- `moldette-mapper`: `Rule::replace` replaces each match of a pattern with a
  text in which `${n}` and `${name}` are capture groups and `$$` is `$`. A
  pattern that can match the empty text is rejected (#209).
- `moldette-config`: the `replace` op (#209).
- `moldette-core`: `parse_template`, `template_fields` and `TemplatePiece`,
  and `ExplainSource::Template`; `moldette-mapper`: `Rule::template` writes
  the parser fields it names into one text, which `explain` records after the
  reads of those fields; `moldette-config`: the rule key `template`,
  `SourceEntry::Template`, `LineageSource::Template` and
  `DiagnosticKind::ListSourceInTemplate` (#209).
- `moldette-mapper`: `Rule::lowercase` and `Rule::uppercase` with the full
  case mappings of Unicode 16.0.0 compiled in, Final_Sigma included and
  language-specific mappings excluded; `moldette-config`: the `lowercase` and
  `uppercase` ops (#209).
- `moldette`: the `time-zone` feature, which turns on the feature of the same
  name of `moldette-mapper`. The `moldette` command and `moldette-sidecar`
  turn it on (#208).

### Changed

- `moldette-config`: `replace`, `lowercase` and `uppercase` are built-in ops,
  so `Registry::op` rejects an op of those names (#209).
- `moldette`: `FramerBuilder` holds how a stream is split and decoded, and
  `build()` gives a `Framer` for each stream. `Framer::lines`, `json` and
  `multiline` moved to `FramerBuilder`, and `Framer` is no longer `Clone`,
  because the decoders of `encoding_rs` are not (#195).
- `moldette`: a framer decodes its input as UTF-8 before splitting it, and
  stops at the first invalid sequence instead of at the end of the record that
  holds it. The records before the sequence are kept, and an error found in
  them, such as a record over the limit, is reported first (#195).
- `moldette`: a byte order mark at the start of the input is dropped instead
  of starting the first record (#207).

## 0.10.0 (2026-12-11)

This release implements specification 0.10.

### Added

- `moldette-core`: `SpecError::InvalidPattern` with `PatternErrorKind`, which
  tells a syntax error, look-around, a backreference, an atomic group, a
  repetition of a repetition and a pattern beyond a limit apart, and
  `check_pattern`. `RegexLimits` holds the limits the layers compile with
  (#194).
- `moldette-config`: the top-level `limits` section with `regex_size_mib`,
  `regex_cache_mib` and `classify_cache_mib`, in MiB (#193).
- `moldette-parser`: `ParserSpecBuilder::regex_size_limit` and
  `regex_cache_limit` for the patterns of the `regex` format (#193).
- `moldette-mapper`: `MapperSpecBuilder::regex_size_limit`,
  `regex_cache_limit` and `classify_cache_limit` for the patterns of `extract`
  and `classify` (#193).

### Changed

- `moldette-parser`, `moldette-mapper`, `moldette`: a rejected regular
  expression of the `regex` format, `extract`, `classify` or the multi-line
  record start is `SpecError::InvalidPattern` instead of
  `SpecError::InvalidArgument` (#194).
- A repetition applied to a repetition without a group, such as `a++` or
  `a**`, is rejected. The `regex` crate read it as a repetition of a
  repetition, while other engines read `a++` as possessive (#194).
- `moldette-mapper`: the matching cache of a `classify` op is 32 MiB by default
  instead of 2 MiB. With 50 or more rules that use Unicode classes such as
  `\w`, the 2 MiB cache was full and matching slowed down by two orders of
  magnitude (#193).
- Documentation: the configuration keys, field types, ops and response
  statuses, the splitting of input into records, and the text of values,
  regular expressions, timestamps and JSON are defined in `specification/`,
  which every implementation follows, and `docs/CONFIGURATION.md` shows them
  with examples (#197).

## 0.9.1 (2026-12-08)

The Rust workspace moved to `rust/`, and this file to `rust/CHANGELOG.md`
(#158).

### Fixed

- `moldette-config`: a byte order mark at the start of a YAML or JSON
  configuration is skipped. YAML read it as part of the first key and JSON
  failed (#182).
- The crates require `serde_json` 1.0.157, which fixes RUSTSEC-2026-0649 and
  RUSTSEC-2026-0650. `moldette-parser` enables its `raw_value` feature and reads
  untrusted records (#189).

## 0.9.0 (2026-12-03)

### Added

- `moldette-core`, `moldette`: `Context` carries a reference time, and
  `Pipeline::process_with`, `process_batch_with` and `explain_with` take one
  (#149, #152).
- `moldette-mapper`: a `timestamp` format that reads no year, in a rule
  without `year`, takes the year that puts the time closest to the reference
  time (#149, #152).
- `moldette-cli`: `--reference-time <RFC 3339>` gives that reference time
  (#152).
- `moldette-sidecar`: the time a request arrives is its reference time, and a
  `moldette-reference-time` header with an RFC 3339 time replaces it; a header
  that is not one is refused with 400 (#152).
- `moldette-spec`: the `rfc3339` feature with `rfc3339::parse` (#152).
- `moldette-mapper`: the `classify` op gives the value of the first rule whose
  pattern matches the text, with an optional `default` (#151, #153).
- `moldette-core`, `moldette-config`: list fields, written `list: true` with
  an optional `max_items` (1024 by default); `Value::List`,
  `Field::list`, `Field::max_items`, `Field::item_limit` (#150, #154).
- `moldette-mapper`: a `split` without `index` (`Rule::split_all`) makes the
  items of a list field, and the ops after it run on each item. An item that
  fails is left out and reported in `emptied` as `name[index]`; more items
  than `max_items` leave the field emptied (#150, #154).
- `moldette-parser`: in a JSON path, `-` at an array reads every element, such
  as `/items/-/sku`, and gives a list; `FieldRecord::insert_list` and
  `FieldRecord::get_list` (#150, #155).
- `moldette-config`: the checks `ListSourceOfScalarField` and
  `SplitOfListSource` reject a list path read by a field that is not a list or
  split again (#155).
- `moldette-spec`: a list field is a JSON array, and an explain read of a list
  item has `element` (#154).

### Changed

- `moldette-parser`, `moldette-mapper`, `moldette`: a rejected regular
  expression of the `regex` format, `extract`, `classify` or the multi-line
  record start is `SpecError::InvalidPattern` instead of
  `SpecError::InvalidArgument` (#194).
- A repetition applied to a repetition without a group, such as `a++` or
  `a**`, is rejected. The `regex` crate read it as a repetition of a
  repetition, while other engines read `a++` as possessive (#194).

- `moldette-core`: `Value` has the variant `List`, so a `match` over `Value`
  outside the workspace needs an arm for it (#154).
- `moldette-core`: a field name cannot contain `[` or `]`, which mark list
  items in `emptied`; `SpecError::InvalidFieldName` reports it (#154).
- `moldette-config`: `OpEntry::Split::index` is an `Option<usize>` (#154).
- `moldette-config`: `classify` is a built-in op name, so
  `Registry::op("classify", ...)` fails with `RegistryError::BuiltInName`
  (#153).

The syslog example sets the year with `--reference-time` instead of `year`.
`moldette-resp` has no changes besides the version.

## 0.8.0 (2026-11-24)

### Added

- `moldette-sidecar`: `--config-source <url>` reads named configurations from
  an `http` URL every `--config-poll` seconds (5 by default), with
  `If-None-Match`; a changed configuration is built and replaces the one of its
  name, one that fails to build keeps the previous one, one no longer listed
  is removed, and configurations given as files are not replaced. `/readyz`
  answers 503 until the list is first read, and `--config-source-max-bytes`
  limits the list (#135, #142, #143).
- `moldette-sidecar`: `POST /v1/check` checks a configuration without running
  it (#143).
- `moldette-sidecar`: the metrics `moldette_config_source_requests_total` and
  `moldette_config_builds_total`; the series of a removed configuration are
  removed (#143).
- A Claude Code plugin marketplace at the repository root, with a skill that
  writes, checks and deploys configurations (#139).

### Changed

- `moldette-parser`, `moldette-mapper`, `moldette`: a rejected regular
  expression of the `regex` format, `extract`, `classify` or the multi-line
  record start is `SpecError::InvalidPattern` instead of
  `SpecError::InvalidArgument` (#194).
- A repetition applied to a repetition without a group, such as `a++` or
  `a**`, is rejected. The `regex` crate read it as a repetition of a
  repetition, while other engines read `a++` as possessive (#194).

- `moldette-mapper`: a `timestamp` format that reads no time of day reads the
  start of the day, so `[year]-[month]-[day]` gives `2026-11-18T00:00:00Z`
  for `2026-11-18` instead of no value (#136).

### Fixed

- `moldette-cli`, `moldette-sidecar`: an option and its value may be joined
  with `=`, as in `--threads=4`, which was refused before (#137).

The README was rewritten, and the sidecar and troubleshooting documents
moved to `docs/SIDECAR.md` and `docs/TROUBLESHOOTING.md` (#138). The other
crates have no changes besides the version.

## 0.7.0 (2026-11-24)

### Added

- `moldette-sidecar`: several configurations in one sidecar, given as
  `<name>=<config>` and run at `POST /v1/process/<name>`, with `--records`
  and `--record-start` for one configuration when prefixed by its name. The
  configurations share the threads and the limits, and a changed
  configuration takes effect on restart (#114, #122, #123).
- `moldette-sidecar`: the `moldette-config-digest` response header, the
  digest of the configuration that processed the request (#123).
- `moldette-sidecar`: `--metrics-listen <address>` serves `GET /metrics` in
  the OpenMetrics text format: requests by configuration and status code,
  records by response status, request body bytes, request durations and
  requests in progress (#124, #126).

The other crates have no changes besides the version.

## 0.6.0 (2026-11-23)

`moldette-spec` and `moldette-sidecar` are new on crates.io. `moldette-spec`
0.5.0 was published ahead of this release so that 0.6.0 could be published
through trusted publishing; its code is that of 0.6.0.

### Added

- `moldette`: the `framing` feature splits text into records without I/O:
  one per line, one per JSON value or element of a top-level array, or lines
  joined from a start pattern (#106).
- `moldette-cli`: `--records <lines|multiline|json>` and
  `--record-start <regex>`; input files ending in `.gz` are decompressed
  (#107).
- `moldette-spec` (new crate): the JSON form of responses, shared by the
  command and the sidecar, with no dependency between the pipeline crates and
  `serde` (#108).
- `moldette-sidecar` (new crate): an HTTP server that runs one configuration
  over records streamed to `POST /v1/process` and streams the responses in
  input order. Request size, record size, time per request, requests at once
  and memory per request (`--max-buffer-bytes`) are limited; `--health-listen`
  serves probes on a second address (#109, #110, #111, #117).
- Sidecar container image `ghcr.io/charminggroot/moldette-sidecar` for
  `linux/amd64` and `linux/arm64`, with build provenance attestations, and a
  Kubernetes example in `deploy/sidecar` (#111).
- `docs/CONFIGURATION.md`, every configuration key with examples that the
  tests run (#112).
- `examples/configs`: configurations, inputs and outputs for an access log,
  syslog, a JSON API response and a CSV export (#113).

### Changed

- `moldette-parser`, `moldette-mapper`, `moldette`: a rejected regular
  expression of the `regex` format, `extract`, `classify` or the multi-line
  record start is `SpecError::InvalidPattern` instead of
  `SpecError::InvalidArgument` (#194).
- A repetition applied to a repetition without a group, such as `a++` or
  `a**`, is rejected. The `regex` crate read it as a repetition of a
  repetition, while other engines read `a++` as possessive (#194).

- `moldette-cli`: errors in the input refer to `record N` instead of
  `line N`; with one record per line the numbers are the same (#107).

## 0.5.0 (2026-11-21)

### Added

- `moldette-mapper`: `year` and `offset` for the `timestamp` op
  (`Rule::timestamp_with`), what `lookup` writes for a text not in its table
  (`Rule::lookup_with`), and a default value for a rule (`Rule::default`)
  (#97, #98, #99).
- `moldette-parser`: `none_values`, texts read as no value (#100).
- `moldette-config`: the keys of these features and
  `LineageField::default`. The digest of a configuration without them is the
  same as in 0.4.0.
- `moldette-cli`: `--threads <n>` for `run` and `explain`, by default the
  number of available cores, keeping the input order (#101).

### Changed

- `moldette-parser`, `moldette-mapper`, `moldette`: a rejected regular
  expression of the `regex` format, `extract`, `classify` or the multi-line
  record start is `SpecError::InvalidPattern` instead of
  `SpecError::InvalidArgument` (#194).
- A repetition applied to a repetition without a group, such as `a++` or
  `a**`, is rejected. The `regex` crate read it as a repetition of a
  repetition, while other engines read `a++` as possessive (#194).

- `moldette-cli`: the keys of a response are written in the order `status`,
  `fields` (in schema order), `emptied` (#101).

## 0.4.0 (2026-11-20)

### Added

- `moldette-cli` (new crate): the `moldette` command with `check`, `run` and
  `explain` (#87, #88, #89).
- Fuzz targets for each parser format and for the pipeline, built on pull
  requests and run weekly (#90, #92).

The library crates were published through trusted publishing (#83, #94).

## 0.3.0 (2026-11-20)

First public release, and the first release on crates.io: `moldette`,
`moldette-config`, `moldette-parser`, `moldette-mapper`, `moldette-resp` and
`moldette-core` (#77 to #82).

## 0.2.0 (2026-11-19)

### Changed

- `moldette-parser`, `moldette-mapper`, `moldette`: a rejected regular
  expression of the `regex` format, `extract`, `classify` or the multi-line
  record start is `SpecError::InvalidPattern` instead of
  `SpecError::InvalidArgument` (#194).
- A repetition applied to a repetition without a group, such as `a++` or
  `a**`, is rejected. The `regex` crate read it as a repetition of a
  repetition, while other engines read `a++` as possessive (#194).

- Fewer allocations per record in the parser and the mapper (#72, #73).
- Public API cleanup before the first public release: `MissingSectionError`,
  `Config::lineage`, and `#[non_exhaustive]` on `ExplainSource` and
  `Severity` (#75).

Benchmarks per crate, input size and thread count were added (#68, #71), with
a CI check of allocations per record (#74).

## 0.1.0 (2026-11-19)

The parser, mapper and resp layers, YAML and JSON configuration with checks
between sections and lineage, and the `moldette` pipeline (milestones M0 to
M5).
