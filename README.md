<p align="center"><img src="https://raw.githubusercontent.com/CharmingGroot/moldette/main/docs/images/icon.png" width="128" height="128" alt=""></p>

# moldette

English | [한국어](https://github.com/CharmingGroot/moldette/blob/main/README.ko.md)

moldette checks incoming records against a schema you declare and tells you,
for every record, whether it fits and what is wrong with it.

When a source stops sending data in the agreed format, it often shows up much
later, as an empty field in a table. By then it is hard to tell which records
went wrong. moldette reports it for each record, where the data comes in.

## How it works

![Four records pass through the parser, the mapper and resp, which one configuration file describes. Each gives one result: ok, ok with the emptied field paid_at, missing_required because total is not a number, and malformed because it is not JSON. The same pipeline runs as a command, an HTTP sidecar, a Rust or Kotlin library and in the browser.](https://raw.githubusercontent.com/CharmingGroot/moldette/main/docs/images/architecture.svg)

- **parser** reads each record into named texts.
- **mapper** fills each field of the schema from those texts and converts it to
  the declared type. A text that does not convert leaves its field empty.
- **resp** compares the result with the schema and gives the record its status.

One configuration file describes all three, and it is checked before any record
is read.

## Example

Declare the format you expect, and where each field is read from:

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

Suppose these records arrive:

```text input
{"id":"A-1","status":"paid","total":25.5,"paid_at":"2026-11-18T09:30:00Z"}
{"id":"A-2","status":"paid","total":12,"paid_at":"yesterday"}
{"id":"A-3","status":"open","total":"n/a"}
not json
```

`moldette run order.yaml orders.ndjson` gives one result for each of them:

```json output
{"status":"ok","fields":{"id":"A-1","status":"paid","total":25.5,"paid_at":"2026-11-18T09:30:00Z"},"emptied":[]}
{"status":"ok","fields":{"id":"A-2","status":"paid","total":12.0},"emptied":["paid_at"]}
{"status":"missing_required","fields":["total"],"emptied":["total"],"record":3}
{"status":"malformed","reason":"invalid JSON: expected ident at line 1 column 2","record":4}
```

| Result | What it tells you |
|---|---|
| `ok` | the record fits the schema, and its fields have the declared types |
| `ok` with a field in `emptied` | the record fits, but an optional field held text that does not convert, here `"yesterday"` |
| `missing_required` | the required fields without a value; one that is also in `emptied` held text that does not convert, the others had no text |
| `malformed` | why the record could not be read |

`record` is the number of the record in the input.

The configuration is checked before any record is read. With `totl` written
instead of `total` in the parser section, `moldette check order.yaml` stops
with:

```text
error: order.yaml: schemas[0].fields[2]: required field `total` has no source in any record at line 7, column 9
warning: order.yaml: parser.fields.totl: no rule reads field `totl` at line 12, column 44
```

## When to use it

moldette fits when

- several sources describe the same thing in different formats and you need one
  schema for all of them
- rejected records need a reason you can store, count or send back
- the rules should live in a file that is reviewed and checked, not in code

It does not fit when

- a rule needs conditionals or arithmetic: the configuration has a fixed set of
  operations, and anything else is written as a Rust or Kotlin type
- records have to be joined, aggregated, deduplicated or split: one record in
  gives one result out
- you want one tool that also fetches and stores the data: moldette reads files,
  standard input or HTTP requests and writes JSON lines with flat fields

## Getting started

To try it without installing anything, edit an example in the
[playground](https://charminggroot.github.io/moldette/). It runs in the browser
and sends nothing.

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

In a script, `moldette run --require-ok` exits with status 3 when a record does
not fit. `moldette run --report-unknown` lists the fields that the configuration
does not know, which shows when a source starts to send something new, and
`--report-fields` counts the records that have a value for each output field,
which shows when one stops arriving.

`explain` adds, for each field, the text that was read, the output of each
operation and the converted value. Configurations for an nginx access log,
syslog, a JSON API response and a CSV export are in
[`examples/configs`](https://github.com/CharmingGroot/moldette/tree/main/examples/configs).

## What it supports

| | |
|---|---|
| Input | JSON, CSV and other delimited text with or without a header row, `key=value` pairs, and text read with a regular expression; a field can hold a body in another of these formats |
| Operations | trim, split, extract, replace, change case, look up in a table, classify by pattern, parse timestamps, combine fields with a template |
| Filling a field | from one field or the first of several, with a fallback, a default or a constant |
| Output types | string, int, float, bool, timestamp, IP address, and lists of them |
| Regular expressions | the syntax of the Rust `regex` crate, matched in linear time; [`limits.backtrack_steps`](https://github.com/CharmingGroot/moldette/blob/main/docs/CONFIGURATION.md#backtrack_steps) also allows look-around and backreferences, with a bound on their steps |
| Encodings | UTF-8 and the others of the WHATWG Encoding Standard, such as EUC-KR and Shift_JIS |

## Ways to run it

The same configuration runs in each of them. The Kotlin library rejects a few
regular expressions that the others accept; its README lists them.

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
| [`specification/`](https://github.com/CharmingGroot/moldette/tree/main/specification) | what a configuration means, and the cases that both implementations have to pass |
| [`rust/`](https://github.com/CharmingGroot/moldette/tree/main/rust) | the reference implementation: the library crates, the command, the sidecar and the playground |
| [`kotlin/`](https://github.com/CharmingGroot/moldette/tree/main/kotlin) | the implementation for the JVM, with the same modules and the same results |
| [`examples/configs/`](https://github.com/CharmingGroot/moldette/tree/main/examples/configs) | configurations to start from |
| [`plugins/`](https://github.com/CharmingGroot/moldette/tree/main/plugins/moldette) | the Claude Code plugin |

`parser`, `mapper` and `resp` are separate crates that depend only on the shared
types in `moldette-core`, so each of them can be used alone.

## Documentation

- [Configuration guide](https://github.com/CharmingGroot/moldette/blob/main/docs/CONFIGURATION.md): an example of each format and
  operation
- [Troubleshooting](https://github.com/CharmingGroot/moldette/blob/main/docs/TROUBLESHOOTING.md): why a field is empty, and what
  the messages of `moldette check` mean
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
