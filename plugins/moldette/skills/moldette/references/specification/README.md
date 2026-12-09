# moldette specification

Status: Draft\
Version: 0.9\
Date: 2026-12-09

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
| `parser.md` | the `parser` section and its formats |
| `mapper.md` | the `mapper` section, rules, ops and lists |
| `resp.md` | the `resp` section and the status of a response |

These are not written yet; until they are, the behavior is defined where the
last column says.

| Document | Content | Until written |
|---|---|---|
| `framing.md` | splitting input into records (lines, JSON, multi-line), record length limit | the `framing` module of the `moldette` crate |
| `syntax/` | regular expression syntax, number syntax and floating-point text, timestamp formats, JSON input | the normative references below and `../kotlin/README.md` |
| `schema/` | JSON Schema of the configuration and of a response | none |

| Directory | Content |
|---|---|
| `conformance` | configurations, inputs and the responses every implementation must give for them |
| `reference-cases` | results of the reference implementation, per layer, that other implementations compare with, and the Unicode tables of the regular expression syntax |

`reference-cases` is written by `../rust/tools/reference-cases`;
`../kotlin/README.md` gives the command for each file.

## Versions

The specification has a version `MAJOR.MINOR`. Version 0.9 describes the
behavior of the Rust crates 0.9. A change that adds or changes behavior
increments `MINOR`; a change of wording only does not change the version.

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
- the time to process a record, which grows linearly with its length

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
