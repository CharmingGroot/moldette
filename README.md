<p align="center"><img src="https://raw.githubusercontent.com/CharmingGroot/moldette/main/docs/images/icon.png" width="128" height="128" alt=""></p>

# moldette

English | [한국어](https://github.com/CharmingGroot/moldette/blob/main/README.ko.md)

moldette validates input records against a declared schema and reports, for
each record, whether it conforms and the reason when it does not.

A change in the format of a source is often discovered late, as an empty field
in a table, when the records that caused it are difficult to identify. moldette
reports the result of each record at the point of ingestion.

## How it works

![Four input records processed by the parser, the mapper and resp. The first is ok, the second is ok with a failed conversion of paid_at, the third is missing_required because the required field total has no value, and the fourth is malformed because it is not JSON. The same pipeline runs as a CLI, an HTTP sidecar, a Rust or Kotlin library and in the browser.](https://raw.githubusercontent.com/CharmingGroot/moldette/main/docs/images/architecture.svg)

- **parser**: extracts the text of each field from a record.
- **mapper**: maps the extracted texts to the fields of the schema and converts
  them to the declared types. A field whose conversion fails has no value.
- **resp**: validates the converted record against the schema and determines its
  status.

A single configuration file defines the three stages. It is validated before any
record is processed.

## Example

Declare the input format and the path of each field:

```yaml
schemas:
  - name: order
    version: 1
    fields:
      - {name: id, type: string, required: true}
      - {name: status, type: string}
      - {name: total, type: float, required: true}
      - {name: paid_at, type: timestamp}

parser:
  format: json
  fields: {id: /id, status: /status, total: /total, paid_at: /paid_at}

mapper:
  schema: {name: order, version: 1}

resp:
  schema: {name: order, version: 1}
```

Input records:

```text input
{"id":"A-1","status":"paid","total":25.5,"paid_at":"2026-11-18T09:30:00Z"}
{"id":"A-2","status":"paid","total":12,"paid_at":"yesterday"}
{"id":"A-3","status":"open","total":"n/a"}
not json
```

`moldette run order.yaml orders.ndjson` writes one result per record:

```json output
{"status":"ok","fields":{"id":"A-1","status":"paid","total":25.5,"paid_at":"2026-11-18T09:30:00Z"},"emptied":[]}
{"status":"ok","fields":{"id":"A-2","status":"paid","total":12.0},"emptied":["paid_at"]}
{"status":"missing_required","fields":["total"],"emptied":["total"],"record":3}
{"status":"malformed","reason":"invalid JSON: expected ident at line 1 column 2","record":4}
```

| Result | Meaning |
|---|---|
| `ok` | the record conforms to the schema, and its fields have the declared types |
| `ok` with a field in `emptied` | the record conforms, but the conversion of an optional field failed, here `"yesterday"` |
| `missing_required` | the required fields without a value; for a field that is also in `emptied` the conversion failed, and the others had no text in the input |
| `malformed` | the reason the record could not be parsed |

`record` is the number of the record in the input.

The configuration is validated before any record is processed. With `totl` written
instead of `total` in the parser section, `moldette check order.yaml` stops
with:

```text
error: order.yaml: schemas[0].fields[2]: required field `total` has no source in any record at line 7, column 9
warning: order.yaml: parser.fields.totl: no rule reads field `totl` at line 12, column 44
```

## When to use it

moldette is suitable when

- several sources provide the same data in different formats, and one schema is
  required for all of them
- the reason for each rejected record has to be stored, counted or returned to
  the sender
- the rules are to be maintained in a file that can be reviewed and validated,
  not in code

It is not suitable when

- a rule needs conditionals or arithmetic: the configuration has a fixed set of
  operations, and anything else is written as a Rust or Kotlin type
- records have to be joined, aggregated, deduplicated or split: each record has
  exactly one result
- one tool is to fetch and store the data as well: moldette reads files,
  standard input or HTTP requests and writes JSON Lines without nesting

## Getting started

The [playground](https://charminggroot.github.io/moldette/) runs editable
examples without an installation. It runs in the browser and sends no data.

Download the `moldette` command from a
[GitHub Release](https://github.com/CharmingGroot/moldette/releases), or
install it with Cargo:

```bash
cargo install moldette-cli
```

Save the configuration above as `order.yaml` and the records as
`orders.ndjson`, then:

```bash
moldette check order.yaml
moldette run order.yaml orders.ndjson
moldette explain order.yaml orders.ndjson
```

Options of `moldette run`:

| Option | Behavior |
|---|---|
| `--require-ok` | exits with status 3 when a record does not conform |
| `--report-unknown` | lists the input fields that the configuration does not name, which identifies fields added by a source |
| `--report-fields` | counts the records with a value for each output field, which identifies fields that a source no longer sends |

`explain` adds the extracted text, the output of each operation and the
converted value of each field. Configurations for an nginx access log,
syslog, a JSON API response and a CSV export are in
[`examples/configs`](https://github.com/CharmingGroot/moldette/tree/main/examples/configs).

## What it supports

| | |
|---|---|
| Input | JSON, CSV and other delimited text with or without a header row, `key=value` pairs, and text read with a regular expression; a body in another of these formats inside a field |
| Operations | trim, split, extract, replace, change case, look up in a table, classify by pattern, parse timestamps, combine fields with a template |
| Filling a field | from one field or the first of several, with a fallback, a default or a constant |
| Output types | string, int, float, bool, timestamp, IP address, and lists of them |
| Regular expressions | the syntax of the Rust `regex` crate, matched in linear time; [`limits.backtrack_steps`](https://github.com/CharmingGroot/moldette/blob/main/docs/CONFIGURATION.md#backtrack_steps) also allows look-around and backreferences, with a bound on their steps |
| Encodings | UTF-8 and the others of the WHATWG Encoding Standard, such as EUC-KR and Shift_JIS |

## Ways to run it

All of them use the same configuration. The Kotlin library does not support some
regular expressions; its README lists them.

| | Use it for | Get it |
|---|---|---|
| `moldette` command | files and standard input, on every core, in input order | a [release binary](https://github.com/CharmingGroot/moldette/releases) for Linux, macOS or Windows, or `cargo install moldette-cli` |
| `moldette-sidecar` | an application in any language, over HTTP; see the [sidecar guide](https://github.com/CharmingGroot/moldette/blob/main/docs/SIDECAR.md) | the image `ghcr.io/charminggroot/moldette-sidecar`, or `cargo install moldette-sidecar` |
| Rust library | calling it from a Rust program | `cargo add moldette` |
| Kotlin library | calling it on the JVM, Java 17 or later; see its [README](https://github.com/CharmingGroot/moldette/blob/main/kotlin/README.md) | `io.github.charminggroot:moldette` on Maven Central |

In Rust:

```rust
use moldette::{Context, Pipeline};
use moldette::config::{Config, Registry};

let specs = Config::from_yaml(yaml)?.build(&Registry::new())?;
let pipeline = Pipeline::from_specs(&specs)?;
for response in pipeline.process_iter(records, &Context::default()) {
    // Ok, Malformed, MissingRequired or Emptied
}
```

The built pipeline is immutable and can be shared across threads. A program
for a musl target that processes records on several threads should set a global
allocator; the [crate documentation](https://docs.rs/moldette) explains why.

Release binaries and images carry build provenance attestations:

    gh attestation verify moldette-cli-0.16.1-x86_64-unknown-linux-musl.tar.gz -R CharmingGroot/moldette

## In this repository

| Directory | Content |
|---|---|
| [`specification/`](https://github.com/CharmingGroot/moldette/tree/main/specification) | what a configuration means, and the conformance cases for both implementations |
| [`rust/`](https://github.com/CharmingGroot/moldette/tree/main/rust) | the reference implementation: the library crates, the command, the sidecar and the playground |
| [`kotlin/`](https://github.com/CharmingGroot/moldette/tree/main/kotlin) | the implementation for the JVM, with the same modules and the same results |
| [`examples/configs/`](https://github.com/CharmingGroot/moldette/tree/main/examples/configs) | example configurations |
| [`plugins/`](https://github.com/CharmingGroot/moldette/tree/main/plugins/moldette) | the Claude Code plugin |

`parser`, `mapper` and `resp` are separate crates that depend only on the shared
types in `moldette-core`, so each of them can be used separately.

## Documentation

- [Configuration guide](https://github.com/CharmingGroot/moldette/blob/main/docs/CONFIGURATION.md): an example of each format and
  operation
- [Troubleshooting](https://github.com/CharmingGroot/moldette/blob/main/docs/TROUBLESHOOTING.md): causes of missing values and
  the messages of `moldette check`
- [Sidecar guide](https://github.com/CharmingGroot/moldette/blob/main/docs/SIDECAR.md): several configurations, limits, metrics and
  Kubernetes
- [Specification](https://github.com/CharmingGroot/moldette/tree/main/specification): every configuration key and the exact
  behavior, with the cases each implementation must pass
- [Claude Code plugin](https://github.com/CharmingGroot/moldette/tree/main/plugins/moldette): helps write and check
  configurations; `/plugin marketplace add CharmingGroot/moldette`, then
  `/plugin install moldette@moldette`
- [Changelog](https://github.com/CharmingGroot/moldette/blob/main/rust/CHANGELOG.md) and [plan](https://github.com/CharmingGroot/moldette/blob/main/docs/PLAN.md)

## Status

moldette is at version 0.x and maintained by one person. A minor release may
change the configuration format, the output and the public API; a patch release
does not. The Rust crates 0.16 implement version 0.14 of the specification, and
the Kotlin modules 0.4 do as well. The crates require Rust 1.88 or later.

## Contributing

Issues are welcome, in English or Korean. Pull requests are accepted only for
issues assigned by the maintainer; see
[CONTRIBUTING.md](https://github.com/CharmingGroot/moldette/blob/main/CONTRIBUTING.md). Report vulnerabilities as described in
[SECURITY.md](https://github.com/CharmingGroot/moldette/blob/main/SECURITY.md).

## License

Apache-2.0. See [LICENSE](https://github.com/CharmingGroot/moldette/blob/main/LICENSE).
