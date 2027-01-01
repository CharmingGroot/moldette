# moldette plan

moldette turns one raw record into one record of a declared output schema.
This document is an overview. Design decisions and open questions are tracked
as issues labeled `type:decision`; filter by `layer:*` or `area:*`.

## Scope

In scope:

- splitting an input stream into raw records: lines, multi-line records, JSON values (#103)
- parsing a raw record into named fields
- mapping those fields onto a declared output schema
- returning the result, or the reason it failed, as a value

Out of scope:

- fetching data (connections, credentials, paging, rate limits, offsets)
- storage, deduplication, quarantine
- enrichment that needs an external lookup
- anything spanning more than one record (aggregation, joins)

moldette is a Rust library. A command-line tool runs a configuration over
files or standard input (#84), and a sidecar processes records over HTTP from
a container in the application's pod (#103). A Kotlin implementation for the
JVM is built in `kotlin/` alongside the Rust one in `rust/` (#158). Other
language bindings follow later (#2).

## Layers

```
                     configuration
         specs (built once) |  |  |
           +----------------+  |  +-----------------+
           v                   v                    v
raw --> parser --FieldRecord--> mapper --Mapped--> resp --> Response
```

| Layer | Spec | Input | Output |
|---|---|---|---|
| parser | `ParserSpec` | one raw record | `FieldRecord` |
| mapper | `OutputSchema` and rules | `FieldRecord` | `Mapped` |
| resp | `OutputSchema` | `Mapped` | `Response` |
| configuration | - | configuration model | layer specs, lineage, validation report |

Each layer is usable on its own and exchanges only `moldette-core` types (#3).

| Use | configuration | parser | mapper | resp |
|---|---|---|---|---|
| full pipeline from one configuration file | yes | yes | yes | yes |
| normalize raw input into `FieldRecord` | | yes | | |
| map already parsed data onto a schema | | | yes | |
| check required fields of records produced elsewhere | | | | yes |
| validate rules and compute lineage without running | yes | spec only | spec only | spec only |

## Crates

```
moldette-core      Value, FieldRecord, OutputSchema, Mapped, Response, SpecError
   ^      ^      ^
parser  mapper  resp          each depends on core only; mapper also on moldette-expr
   ^      ^      ^
moldette-config     configuration -> specs, cross-layer checks, lineage
   ^
moldette            pipeline facade, layers selected by feature; record framing
   ^           ^
moldette-cli   moldette-sidecar    `moldette` binary; record processing over HTTP, container image
   |           |
   v           v
moldette-spec       output formats of responses (JSON); depends on moldette-core only
```

`moldette-expr` holds the expression language and depends on core only (#341).
No pipeline crate depends on `moldette-spec`, so the library has no
serialization dependency (#84).

## Built-in components

| Layer | Components |
|---|---|
| parser | `json`, `delimited`, `regex`, `kv` (`value_end` #330), `text` (#334), header + body composition; `empty_as_none`, `none_values` (#95), `ignored` (#252), `columns` and `header` (#125) |
| mapper | rule keys `target`, `from`, `coalesce`, `constant`, `template` (#209), `candidates` (#331), `expr` (#341), `via`, `fallback` (#14), `default` (#95); ops `trim`, `split`, `extract`, `replace`, `lowercase`, `uppercase` (#209), `lookup` (`default`, `keep_unmatched`), `timestamp` (`year`, `offset`, `time_zone` #208, the caller's reference time #149), `classify` (`default`, #151), `empty_as_none`; implicit coercion to string, int, float, bool, timestamp, ip; `explain` (#6, #39) |
| resp | statuses `Ok`, `Malformed`, `MissingRequired`, `Emptied` (strict mode, #5); strict mode |

Custom parsers and ops are registered as Rust types. `expr` and `when` take an
expression language (#341, instead of #4).

## Cross-cutting rules

| Topic | Rule | Decision |
|---|---|---|
| errors | rule errors at spec build (`SpecError`); data errors as values per record | #3 |
| concurrency | specs and plans immutable, `Send + Sync`; processing takes `&self`; no threads spawned | #8 |
| observability | library crates emit `tracing` signals only; exporters belong to the caller | #7 |
| portability | no I/O, no global state; every library crate builds for `wasm32-unknown-unknown`; `moldette-cli` and `moldette-sidecar` are host only; `moldette-playground`, not published, runs the pipeline in the browser | #2, #84, #103, #253 |
| CI | each affected crate checked on its own | #9 |
| toolchain | library crates declare `rust-version`, checked in CI | #78 |
| fuzzing | parser formats and pipeline `process` fuzzed with `cargo-fuzz`; no panic on any input | #84 |
| publishing | crates published from 0.3.0 on, in dependency order | #10 |

## Milestones

Each layer milestone starts with its standalone API and ends with tests that
use core types only. M0 to M5 make up v0.1 (tag `v0.1.0`); the v0.2
improvements are tagged `v0.2.0`, the first public release `v0.3.0`, the
CLI release `v0.4.0`, the configuration and parallel CLI release `v0.5.0`
the first users, input shapes and sidecar release `v0.6.0`, the sidecar
configurations and metrics release `v0.7.0`, the configuration source and
user guide release `v0.8.0`, the reference time, classification and lists
release `v0.9.0`, the specification and regular expression limits release
`v0.10.0`, the encodings, time zones and text ops release `v0.11.0`, the
record buffers release `v0.12.0`, the rejection reasons release `v0.13.0`,
the error messages release `v0.14.0`, the CSV header release `v0.15.0`, the
backtracking patterns release `v0.16.0`, the year parts and line limit
release `v0.17.0`, the conditions release `v0.18.0`, the classifiers release
`v0.19.0`, the rule checks release `v0.20.0`, the library use release
`v0.21.0`, the expressions release `v0.22.0`, the faster expressions
release `v0.23.0`, the public types release `v0.24.0`, the settled
expressions release `v0.25.0`, the stable expressions release `v0.26.0`, the
blanks of `kv` records release `v0.27.0`, the numeric functions release
`v0.28.0` and the shared ops release `v0.29.0`.

### M0 core

- `Value` representation, empty vs absent, field lookup, timestamp type (#13)
- `FieldRecord`, `OutputSchema`, `Mapped`, `Response`, `SpecError`
- `Send + Sync` assertions on public types
- repository baseline: `SECURITY.md`, Dependabot

### M1 parser

1. standalone API, `ParserSpec` builder
2. `json`
3. `delimited`
4. `regex`
5. `kv`
6. header + body composition
7. custom parser registration
8. `tracing` feature, `moldette.*` names, spans and events
9. standalone tests

### M2 mapper

1. standalone API, rule builder
2. rule execution: `from`, `fallback`
3. implicit coercion
4. `via` chains
5. built-in ops
6. custom op registration (#15)
7. spans and events
8. standalone and multi-threaded tests
9. `explain` (#39)

### M3 resp

1. standalone API
2. statuses
3. emptied-field report, strict mode
4. spec version (`RespSpec::schema()`)
5. batch API
6. per-status counts; durations from `tracing` spans (#7)
7. standalone tests

### M4 configuration

1. configuration model, YAML and JSON, unknown keys rejected (#14)
2. lowering into layer specs
3. cross-layer checks
4. immutable versioned plan, deprecated-field report
5. lineage from the plan

### M5 moldette

1. pipeline API, layers selected by feature
2. end-to-end tests over JSON API responses, CSV and nginx access logs
3. `tracing` to OpenTelemetry (OTLP) example

### v0.2 improvements

1. benchmarks per dependency branch (core, parser, mapper, resp, configuration, pipeline); records of 100 B, 10 KiB and 1 MiB, batches of 1 MiB and 16 MiB; records per second and MB/s (#64)
2. fewer allocations per record in parse and process
3. throughput scaling at 2, 4 and 8 threads
4. allocations per record checked in CI (#64)
5. public API review before the first public release (#66)

### v0.3 first public release

1. README in plain text, without images or badges
2. crate docs and metadata (`keywords`, `categories`, `readme`, `rust-version`); `publish = false` removed from the library crates
3. `CONTRIBUTING.md`, issue and pull request templates, code of conduct (#12)
4. OpenSSF Scorecard workflow, which runs once the repository is public
5. in order, each confirmed by the maintainer first (#10): public repository; repository settings that need a public repository (ruleset for `main`, private vulnerability reporting, secret scanning); crates.io release 0.3.0 in dependency order

### v0.4 CLI and fuzzing

1. `moldette-cli` crate with `check`: validation report and lineage, non-zero exit on errors (#84)
2. `run`: one record per line from a file or standard input, one JSON `Response` per line, status counts at the end
3. `explain`: `run` with the explain record of each record
4. fuzz targets for `json`, `delimited`, `regex`, `kv`, header + body composition and pipeline `process`, seeded from test fixtures
5. fuzzing in CI: weekly and manual runs per target; fuzz targets built on pull requests
6. release 0.4.0, confirmed by the maintainer first: library crates through trusted publishing; `moldette-cli` published first by the maintainer, then added to trusted publishing (#10)
7. OpenSSF Scorecard follow-ups: `SECURITY.md` with the reporting channel, response time and supported versions; CodeQL analysis on pull requests and `main`

### v0.5 configuration and parallel CLI

1. `timestamp` op: `year` and `offset` arguments for formats without them (#95)
2. `lookup` op: `default` and `keep_unmatched` arguments for values outside the table
3. rule key `default`: a constant when no source text is read, recorded in lineage and explain
4. parser key `none_values`: texts read as absent
5. CLI `--threads`, defaulting to the available cores: parsing and mapping in parallel batches, output in input order, batch size set by measurement
6. regex parser: cost per record measured, improvement decided from the result
7. the public log samples of #95 normalized again and compared with 0.4.0; release 0.5.0, confirmed by the maintainer first

### v0.6 first users, input shapes and sidecar

1. `moldette::framing`: record framing without I/O for `lines`, `multiline` (a record start pattern) and `json` (concatenated values or the elements of a top-level array), fed text in chunks (#103)
2. CLI `--records <lines|multiline|json>` and `--record-start <pattern>`; input files ending in `.gz` decompressed
3. `moldette-spec`: the JSON representation of responses, moved out of the CLI and shared with the sidecar. `moldette-sidecar`: a separate binary run in the application's pod, with one configuration loaded at start; `POST /v1/process` frames the streamed request body into records, processes them in parallel and streams NDJSON responses in input order; `GET /healthz` and `GET /readyz` for probes; no explain or lineage, which the CLI covers; listening on `127.0.0.1` by default, with limits on request size and processing time
4. sidecar container image: distroless static with the sidecar binary only, run as a non-root user on a read-only file system, for `linux/amd64` and `linux/arm64`, pushed to GHCR from tags with artifact attestations; a Kubernetes example with the sidecar in a pod and a restricted security context
5. `docs/CONFIGURATION.md`: every configuration key and op argument, with the example YAML checked by tests
6. `examples/configs/`: configurations, inputs and expected outputs for an access log, syslog, a JSON API response and a CSV export, run by the CLI in CI
7. `CHANGELOG.md` and the 0.x compatibility rule: minor versions may change the public API, the configuration format and the CLI output; patch versions do not
8. CLI binaries for Linux (x86_64, aarch64), macOS (x86_64, aarch64) and Windows (x86_64), attached to GitHub Releases from tags with checksums and artifact attestations
9. release 0.6.0, confirmed by the maintainer first

### v0.7 sidecar configurations and metrics

1. named configurations in one sidecar, each at `POST /v1/process/<name>` with its own record framing; shared threads and limits; a changed configuration takes effect on restart; the configuration digest in a response header (#114, #122)
2. sidecar metrics at `GET /metrics` on `--metrics-listen`, in the OpenMetrics text format: requests by configuration and status code, records by response status, request body bytes, request durations, requests in progress (#124)
3. `CHANGELOG.md` updated; release 0.7.0, confirmed by the maintainer first

### v0.8 configuration source and user guide

1. README rewritten; sidecar and troubleshooting documents (#138)
2. date-only `timestamp` formats read the start of the day (#136)
3. options joined with their values by `=` (#137)
4. a Claude Code plugin marketplace and skill (#139)
5. sidecar configurations read from an `http` URL at an interval, `POST /v1/check` (#135, #142)
6. `CHANGELOG.md` and the plugin version updated; release 0.8.0, confirmed by the maintainer first

### v0.9 reference time, classification and lists

1. a reference time from the caller gives the year of a `timestamp` format that reads none: `Context` in the library, `--reference-time` in the CLI, the arrival time or a `moldette-reference-time` header in the sidecar (#149)
2. a `classify` op: the value of the first matching pattern, with a `default` (#151)
3. lists of one scalar type as output fields: `list` and `max_items` on schema fields, `split` without `index`, failed items reported as `name[index]`; JSON array paths in the parser (#150)
4. `CHANGELOG.md` and the plugin version updated; release 0.9.0, confirmed by the maintainer first

### v0.10 specification and regular expression limits

1. the specification in `specification/`, which every implementation follows, with the conformance cases and the reference results (#197)
2. the `limits` section for the compiled size and caches of regular expressions (#193)
3. the kinds of pattern errors, and the rejection of a repetition of a repetition (#194)
4. `CHANGELOG.md` and the plugin version updated; release 0.10.0, confirmed by the maintainer first

### v0.11 encodings, time zones and text ops

1. input decoded before it is split: UTF-8 or another encoding of the WHATWG Encoding Standard, an error or U+FFFD for invalid sequences, the byte order mark dropped, with `--encoding` and `--invalid-bytes` in the command and the sidecar (#195, #207)
2. an IANA time zone for a `timestamp` format that reads no offset (#208)
3. the `replace`, `lowercase` and `uppercase` ops and the `template` source of a rule (#209)
4. `CHANGELOG.md` and the plugin version updated; release 0.11.0, confirmed by the maintainer first

### v0.12 record buffers and pattern errors

1. `Pipeline::process_iter`, one set of buffers for all records of an iteration, used by the command and the sidecar (#223)
2. fewer copies and allocations per record: owned values in the mapper (#235), nested paths in the `json` format (#236)
3. pattern errors that name the `classify` rule over the size limit (#220) and the named backreferences (#221)
4. `CHANGELOG.md` and the plugin version updated; release 0.12.0, confirmed by the maintainer first

### v0.13 rejection reasons and unknown fields

1. `emptied` in a `missing_required` response and the record number in every response but `ok` (#250)
2. `--require-ok`, an exit status for records that are not `ok` (#251)
3. `--report-unknown` and the parser key `ignored`, the fields that a configuration does not name (#252)
4. README rewritten around an example and when to use moldette
5. `CHANGELOG.md` and the plugin version updated; release 0.13.0, confirmed by the maintainer first

### v0.14 error messages

1. reasons that tell an empty record, another JSON value and invalid JSON apart, the notation of a path and the field types in configuration errors, and a hint at `--records json` (#260)
2. `CHANGELOG.md` and the plugin version updated; release 0.14.0, confirmed by the maintainer first

### v0.15 CSV column names and header

1. `columns` and `header` of a `delimited` parser section, the check of the header before any record in the command and the sidecar, specification 0.13 (#125)
2. `CHANGELOG.md` and the plugin version updated; release 0.15.0, confirmed by the maintainer first

### v0.16 backtracking patterns and field counts

1. `limits.backtrack_steps`, which allows look-around, backreferences, atomic groups and possessive repetitions and bounds their steps, in Rust and Kotlin, specification 0.14 (#196)
2. `--report-fields`, the number of `ok` records with a value for each output field (#271)
3. `CHANGELOG.md` and the plugin version updated; release 0.16.0, confirmed by the maintainer first

### v0.17 year parts and line limit

1. a year that the `timestamp` op reads as a century and its last two digits is kept, and the configuration check warns about a two-digit year without a century, in Rust and Kotlin, specification 0.15 (#289)
2. a carriage return at the end of a chunk or of the input is left out of the record limit, in Rust and Kotlin, specification 0.15 (#292)
3. the `reader-rows` example for rows read by the program's own reader (#290)
4. `CHANGELOG.md` and the plugin version updated; release 0.17.0, confirmed by the maintainer first

### v0.18 conditions

1. `when` on a rule, a condition on one parser field with `equals`, `in`, `matches` or `exists`, and several rules for one field, in Rust and Kotlin, specification 0.16 (#309)
2. `CHANGELOG.md` and the plugin version updated; release 0.18.0, confirmed by the maintainer first

### v0.19 classifiers

1. the op `classify` with thousands of rules, in Rust, and `regex_size_mib` for each of its patterns, specification 0.17 (#316)
2. `all` and `any` in the `when` of a rule, the tests `gt`, `gte`, `lt` and `lte`, and `via` in a condition, in Rust and Kotlin, specification 0.18 (#318)
3. `classifiers` in the mapper section, lists of rules that each give several fields at once, in Rust and Kotlin, specification 0.19 (#320)
4. the line and column of errors that a layer builder returns (#314)
5. `CHANGELOG.md` and the plugin version updated; release 0.19.0, confirmed by the maintainer first

### v0.20 rule checks

1. warnings of the configuration check about rules of `classify` and `classifiers` that never apply because of an earlier rule, in Rust and Kotlin, specification 0.20 (#324)
2. CLI `test`: example records with the values expected of them, compared with the responses, and the classifier rules without an example (#326)
3. `CHANGELOG.md` and the plugin version updated; release 0.20.0, confirmed by the maintainer first

### v0.21 library use

1. the error of an `extract` pattern without exactly one capture group states the reason, in Rust and Kotlin, specification 0.21 (#335)
2. a warning about a `timestamp` format that reads a time in UTC as local time, in Rust and Kotlin, specification 0.21 (#333)
3. `value_end: next_key` of the `kv` format, for values without quotes that contain the pair delimiter, in Rust and Kotlin, specification 0.21 (#330)
4. `candidates` of a rule, sources with their own ops that are tried in order, in Rust and Kotlin, specification 0.21 (#331)
5. `regex_size_kib` of the `limits` section, for size limits below 1 MiB, in Rust and Kotlin, specification 0.21 (#332)
6. the format `text`, which gives the whole record as one field, in Rust and Kotlin, specification 0.21 (#334)
7. `emptied_by` in a response, what gave no value for each emptied field, in Rust and Kotlin, specification 0.21 (#157)
8. `CHANGELOG.md` and the plugin version updated; release 0.21.0, confirmed by the maintainer first

### v0.22 expressions

1. expressions in `expr` and `when`, experimental, in Rust, specification 0.22 (#341)
2. `CHANGELOG.md` and the plugin version updated; release 0.22.0, confirmed by the maintainer first

### v0.23 faster expressions

1. parts that several expressions have in common computed once for a record (#341)
2. a chain of `&&` or `||` one level deep, specification 0.23 (#341)
3. spaces and tabs around the quotes of a `delimited` column (#350)
4. the items of `moldette-core` that `moldette` exports named one by one (#353)
5. `CHANGELOG.md` and the plugin version updated; release 0.23.0, confirmed by the maintainer first

### v0.24 public types

1. room for new field types and response details, and crates that require each other's exact version (#353)
2. `COMPATIBILITY.md`, what version 1.0 keeps (#353)
3. `CHANGELOG.md` and the plugin version updated; release 0.24.0, confirmed by the maintainer first

### v0.25 settled expressions

1. `round(a)`, `floor` and `ceil` that give an `int`, specification 0.24 (#358)
2. `seconds_between`, the time between two timestamps (#359)
3. a warning about `exists` of a column that can be empty (#360)
4. `CHANGELOG.md` and the plugin version updated; release 0.25.0, confirmed by the maintainer first

### v0.26 stable expressions

1. the experimental mark of expressions removed, after a check on public data sets (#341)
2. `CHANGELOG.md` and the plugin version updated; release 0.26.0, confirmed by the maintainer first

### v0.27 blanks of `kv` records

1. spaces and tabs around the keys and the quoted values skipped, specification 0.25 (#367)
2. `CHANGELOG.md` and the plugin version updated; release 0.27.0, confirmed by the maintainer first

### v0.28 numeric functions of expressions

1. `min`, `max`, `abs` and `pow` in expressions, specification 0.26 (#373)
2. `CHANGELOG.md` and the plugin version updated; release 0.28.0, confirmed by the maintainer first

### v0.29 shared ops

1. Leading ops that sources of rules, conditions and classifiers have in common run once for a record (#376)
2. The config reference cases written again (#377)
3. `CHANGELOG.md` and the plugin version updated; release 0.29.0, confirmed by the maintainer first

## After v0.29

| Item | Content |
|---|---|
| Parallel batch | library API, decided from the CLI measurements (#95) |
| Ports | gRPC for the sidecar, Python (#115), sandboxed WASM user ops |
| Input | records split from an array inside an object (#151); XML (#254) |
| Sidecar | `https` configuration source (#140) |
| Distribution | the plugin in Anthropic's plugin directory (#141), a page that runs configurations in the browser (#253) |

## Kotlin implementation

The Kotlin modules match the library crates one to one, with the same
dependency direction; the CLI and the sidecar stay Rust only. Both
implementations follow the specification in `specification/`, Rust is its
reference implementation, and both run the cases of
`specification/conformance/` (#158, #197).

1. the Rust workspace moved to `rust/` (#159)
2. conformance cases and the Rust runner (#168)
3. the Gradle build in `kotlin/`: empty modules, CI and Dependabot (#169)
4. `core`, the contract types, with the Kotlin coding rules recorded in #158
5. the parser, mapper and resp layers, the configuration and the facade, one
   module at a time, until the conformance cases run
6. Maven Central publishing, decided in #158

## Workflow

| Item | Rule |
|---|---|
| branches | `main` plus one short-lived branch per change |
| merge | pull request, `ci-ok` passing, squash merge by the maintainer |
| commit messages | Conventional Commits, imperative mood, signed off (`-s`) |
| pull request body | becomes the squash commit message: background, then changes |
| pull request scope | one milestone item per pull request |
| releases | `vX.Y.Z` tags on `main`; `0.x` until the core contracts are stable; a tag publishes the library crates through trusted publishing after the maintainer approves the `crates-io` environment (#10); `kotlin-vX.Y.Z` tags publish the Kotlin modules to Maven Central after the maintainer approves the `maven-central` environment (#158) |

## Contributing

Pull requests are accepted only for issues assigned by the maintainer (#12).
The rules are in `CONTRIBUTING.md`.

## License

Apache-2.0 (#11).
