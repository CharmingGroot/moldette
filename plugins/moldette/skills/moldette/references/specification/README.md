# moldette specification

Status: Draft\
Version: 0.26\
Date: 2026-12-28

This directory defines what every implementation of moldette does: which
configurations it accepts, how it splits, parses, maps and writes a record,
and which errors it reports. The specification is normative (#197). The Rust
implementation in `../rust` is the reference implementation: it writes the
expected results of the cases. Where an implementation, the reference
implementation included, differs from the specification, the implementation
is fixed.

## Documents

| Document | Content |
|---|---|
| `configuration.md` | file format, reading a configuration, configuration errors, checks between sections |
| `core.md` | schemas, field types, lists, responses |
| `framing.md` | splitting input into records: lines, multi-line records, JSON values |
| `parser.md` | the `parser` section and its formats |
| `mapper.md` | the `mapper` section, rules, ops and lists |
| `expression.md` | the expressions of a rule and of a condition: syntax, types, functions, missing values |
| `resp.md` | the `resp` section and the status of a response |
| `syntax/regex.md` | regular expressions |
| `syntax/values.md` | the text of integers, floats, flags and IP addresses, read and written |
| `syntax/timestamps.md` | RFC 3339 text, the formats of the `timestamp` op, timestamps written |
| `syntax/json.md` | JSON records and the JSON text of a response |

| Directory | Content |
|---|---|
| `conformance` | configurations, inputs and the responses every implementation must give for them |
| `reference-cases` | results of the reference implementation, per layer, that other implementations compare with, and the Unicode tables of the regular expression syntax; `reference-cases/README.md` lists them and how they are written |

A JSON Schema of the configuration and of a response is not written yet.

## Versions

The specification has a version `MAJOR.MINOR`. A change that adds or changes
behavior increments `MINOR`; a change of wording only does not change the
version.

| Version | Change |
|---|---|
| 0.9 | the behavior of the Rust crates 0.9 |
| 0.10 | the behavior of the Rust crates 0.10: the `limits` section of a configuration (#193), the kinds of pattern errors and the rejection of nested repetitions (#194) |
| 0.11 | the behavior of the Rust crates 0.11: the decoding of the input before it is split, in UTF-8 or another encoding of the WHATWG Encoding Standard, the choice between an error and U+FFFD for invalid sequences, and the byte order mark at its start (#195, #207); the `time_zone` argument of the `timestamp` op (#208); the `replace`, `lowercase` and `uppercase` ops and the `template` source of a rule (#209) |
| 0.12 | the `emptied` member of a `missing_required` response and the `record` number of a response other than `ok` (#250); the `ignored` paths of the parser (#252) |
| 0.13 | the `columns` and `header` of the `delimited` format (#125) |
| 0.14 | the `backtrack_steps` limit of a configuration, which allows look-around, backreferences, atomic groups and possessive repetitions and bounds their steps (#196) |
| 0.15 | a year that the `timestamp` op reads as a century and its last two digits is kept, where `year` and the reference time replaced it, and the warning of the configuration check about a `timestamp` format in which a branch reads the last two digits of a year alone (#289); a carriage return at the end of the text read so far is not counted toward the record limit, and one at the end of the input is not part of the last line (#292) |
| 0.16 | the `when` of a rule, a condition on one parser field with `equals`, `in`, `matches` or `exists`, and more than one rule for a field, of which the first that applies fills it (#309) |
| 0.17 | `regex_size_mib` limits each pattern of a `classify` op, where it limited all of them together (#316) |
| 0.18 | `all` and `any` in the `when` of a rule, the tests `gt`, `gte`, `lt` and `lte`, and `via` in a condition (#318) |
| 0.19 | the `classifiers` of the mapper, lists of rules that each give several fields at once (#320) |
| 0.20 | the warnings of the configuration check about rules of a `classify` op or a classifier that never apply because of an earlier rule (#324) |
| 0.21 | the kind `capture_groups` of the error of an `extract` pattern without exactly one capture group (#335); the warning of the configuration check about a `timestamp` format that has `Z`, `UTC` or `GMT` as text and is read in another offset (#333); `value_end` of the `kv` format (#330); the `candidates` of a rule, sources with their own ops that are tried in order (#331); `regex_size_kib` of the `limits` section (#332); the `text` format (#334); the member `emptied_by` of a response, what gave no value for each emptied field (#157) |
| 0.22 | expressions, as the `expr` of a rule and as a `when` written as a text (#341) |
| 0.23 | spaces and tabs around the quotes of a `delimited` column, which made the column one without quotes or the record `malformed` (#350); a chain of `&&` or `||` in an expression is one level deep (#341) |
| 0.24 | in expressions, `round` without `digits` gives an `int`, where it gave a `float`, and the functions `floor` and `ceil` (#358); the function `seconds_between` in expressions (#359); the warning of the configuration check about `exists` of a column that can be empty (#360) |
| 0.25 | spaces and tabs around the keys and the quoted values of a `kv` record, which were part of the key or the value or made the record `malformed` (#367) |
| 0.26 | the functions `min`, `max`, `abs` and `pow` in expressions (#373) |

Each implementation records the specification version it implements in its
README and CHANGELOG. A release of an implementation that fixes a difference
from the specification keeps the specification version.

## Requirement keywords

The key words "MUST", "MUST NOT", "REQUIRED", "SHALL", "SHALL NOT", "SHOULD",
"SHOULD NOT", "RECOMMENDED", "NOT RECOMMENDED", "MAY", and "OPTIONAL" in these
documents are to be interpreted as described in BCP 14 [RFC 2119] [RFC 8174]
when, and only when, they appear in all capitals, as shown here.

## Document form

Each document starts with its status (Draft or Stable), the specification
version and the date of its last change, and has these sections in order:
scope, out of scope, terminology, behavior and errors.

## Scope

The specification covers what gives the same response for the same
configuration and input in every implementation:

- the configuration and whether an implementation accepts it, with the kind
  and key path of a configuration error
- the response to each record
- the time to process a record, which grows linearly with its length, or has
  a fixed bound for a pattern that needs backtracking

It does not cover the programming interface of an implementation, the
command-line options, the HTTP interface of the sidecar, the output of
`explain`, lineage, or the messages and positions that describe an error to
people.

An implementation MAY reject a configuration or an input it cannot process,
with an error. It MUST NOT give a different response that is not an error.
Each implementation lists such limits in its README.

## Changing the specification

A pull request that adds or changes behavior cites the section it changes and
changes, together, the specification, the conformance cases and the reference
implementation. Other implementations follow in later pull requests and keep
the earlier specification version in their README until they do.

## Normative references

| Reference | Used for |
|---|---|
| [RFC 2119], [RFC 8174] | requirement keywords |
| [RFC 8259] | JSON configurations, JSON records and responses |
| [YAML 1.2.2] | YAML configurations |
| [RFC 3339] | timestamp values |
| [RFC 6901] | JSON paths of the `json` format |
| syntax of the Rust `regex` crate 1.13.2, parsed by `regex-syntax` 0.8.12 with the tables of Unicode 16.0.0 ([regex syntax]) | regular expressions |
| format description syntax, version 2, of the Rust `time` crate 0.3.55 ([time format description]) | `timestamp` formats |
| `UnicodeData.txt` and `SpecialCasing.txt` of the Unicode Character Database 16.0.0 ([UCD]) | the `lowercase` and `uppercase` ops |
| IANA Time Zone Database ([tz]) | `time_zone` of the `timestamp` op |
| `compatible` disambiguation of ECMAScript Temporal ([Temporal]) | local times that a time zone transition repeats or skips |
| [WHATWG Encoding Standard] | decoding of the input before it is split |

The versions of `regex-syntax` and `time` are those locked in
`../rust/Cargo.lock`. A change of either version is a change of the
specification when it changes which patterns or formats are accepted or what
they match.

[RFC 2119]: https://www.rfc-editor.org/rfc/rfc2119
[RFC 8174]: https://www.rfc-editor.org/rfc/rfc8174
[RFC 8259]: https://www.rfc-editor.org/rfc/rfc8259
[YAML 1.2.2]: https://yaml.org/spec/1.2.2/
[RFC 3339]: https://www.rfc-editor.org/rfc/rfc3339
[RFC 6901]: https://www.rfc-editor.org/rfc/rfc6901
[regex syntax]: https://docs.rs/regex/1.13.2/regex/#syntax
[time format description]: https://time-rs.github.io/book/api/format-description.html
[WHATWG Encoding Standard]: https://encoding.spec.whatwg.org/
[UCD]: https://www.unicode.org/Public/16.0.0/ucd/
[tz]: https://www.iana.org/time-zones
[Temporal]: https://tc39.es/proposal-temporal/#sec-temporal-disambiguatepossibleepochnanoseconds
