<div align="center">

English | [한국어](https://github.com/CharmingGroot/moldette/blob/main/README.ko.md)

<img src="https://raw.githubusercontent.com/CharmingGroot/moldette/main/docs/images/icon.png" width="128" height="128" alt="">

# moldette

**Turn JSON, CSV and log lines into records of your own schema, with rules written in YAML.**

[![crates.io](https://img.shields.io/crates/v/moldette-cli?label=crates.io)](https://crates.io/crates/moldette-cli)
[![Maven Central](https://img.shields.io/maven-central/v/io.github.charminggroot/moldette?label=maven%20central)](https://central.sonatype.com/artifact/io.github.charminggroot/moldette)
[![CI](https://github.com/CharmingGroot/moldette/actions/workflows/ci.yml/badge.svg?branch=main)](https://github.com/CharmingGroot/moldette/actions/workflows/ci.yml)
[![License](https://img.shields.io/github/license/CharmingGroot/moldette)](https://github.com/CharmingGroot/moldette/blob/main/LICENSE)

[Playground](https://charminggroot.github.io/moldette/) • [Quick start](#quick-start) • [Configuration guide](https://github.com/CharmingGroot/moldette/blob/main/docs/CONFIGURATION.md) • [Examples](https://github.com/CharmingGroot/moldette/tree/main/examples/configs) • [Changelog](https://github.com/CharmingGroot/moldette/blob/main/rust/CHANGELOG.md)

</div>

<img src="https://raw.githubusercontent.com/CharmingGroot/moldette/main/docs/images/records.gif" width="880" alt="Orders arrive as JSON from a web shop, a CSV row from a store register and two lines of a payment log. Each passes through moldette: three come out as records of one schema with id, status, total and paid_at, and the last is missing_required because its total &quot;n/a&quot; is not a number.">

## What is moldette?

The same order can reach you as JSON from one system, a CSV row from another and a
log line from a third, each with its own field names and date format.

moldette reads those records and maps them to the schema you want. A YAML file
says where each value comes from and how to convert it, so a new format doesn't
mean writing another parser.

- **Reads many formats.** JSON, CSV, `key=value` pairs and log lines, including
  JSON inside a log line.
- **Cleans up and converts values.** Extract, replace, look up in a table, classify
  by pattern, parse timestamps or combine fields, in any order.
- **No scripts to write.** Rules are YAML keys, and a value calculated from several
  fields takes a one-line expression. Every rule is checked before it runs.
- **Takes your own ops.** When the built-in ops aren't enough, register an op or
  an input format in your Rust or Kotlin application and use it by name in the
  YAML file.
- **Validates the result.** A record that doesn't fit the schema is reported with
  the reason, and the rest keep going.
- **Finds mistakes before it runs.** A wrong field name or rule in the YAML file is
  an error with a line number.
- **Runs where you need it.** The same file works from the command line, over HTTP,
  and in Rust and Kotlin.

## Quick start

You can try it in the [playground](https://charminggroot.github.io/moldette/)
first. It runs in your browser and doesn't send your data anywhere.

To install the command, use Cargo or download a
[release binary](https://github.com/CharmingGroot/moldette/releases) for Linux,
macOS or Windows:

```bash
cargo install moldette-cli
```

Save this as `order.yaml`:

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

And this as `orders.ndjson`:

```text input
{"id":"A-1","status":"paid","total":25.5,"paid_at":"2026-11-18T09:30:00Z"}
{"id":"A-2","status":"paid","total":12,"paid_at":"yesterday"}
{"id":"A-3","status":"open","total":"n/a"}
not json
```

Then run it:

```bash
moldette run order.yaml orders.ndjson
```

```json output
{"status":"ok","fields":{"id":"A-1","status":"paid","total":25.5,"paid_at":"2026-11-18T09:30:00Z"},"emptied":[]}
{"status":"ok","fields":{"id":"A-2","status":"paid","total":12.0},"emptied":["paid_at"],"emptied_by":{"paid_at":"type"}}
{"status":"missing_required","fields":["total"],"emptied":["total"],"emptied_by":{"total":"type"},"record":3}
{"status":"malformed","reason":"invalid JSON: expected ident at line 1 column 2","record":4}
```

| Status | What happened |
|---|---|
| `ok` | The record fits the schema. If `emptied` lists a field, its text couldn't be converted, like `"yesterday"` here, but the field is optional. `emptied_by` says what rejected it: an op by its name, or `type` when the text doesn't fit the field type. |
| `missing_required` | A required field has no value. If the field is also in `emptied`, it had text that couldn't be converted. |
| `malformed` | The record couldn't be read at all. |

`moldette check` finds mistakes in the YAML file. If you write `totl` instead of
`total` in the `parser` section, it says:

```text
error: order.yaml: schemas[0].fields[2]: required field `total` has no source in any record at line 7, column 9
warning: order.yaml: parser.fields.totl: no rule reads field `totl` at line 12, column 44
```

`moldette test` checks the results of example records you wrote down, so you
notice when a changed rule gives a record another value. See
[Example records](https://github.com/CharmingGroot/moldette/blob/main/docs/CONFIGURATION.md#example-records).

A few options help when you run it on a schedule:

| Option | What it does |
|---|---|
| `--require-ok` | Exits with status 3 if any record failed |
| `--report-unknown` | Lists input fields your configuration doesn't mention, so you notice new ones |
| `--report-fields` | Counts how many records had each field, so you notice when one disappears |

## Use it in your application

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="https://raw.githubusercontent.com/CharmingGroot/moldette/main/docs/images/runtimes-dark.svg">
  <img src="https://raw.githubusercontent.com/CharmingGroot/moldette/main/docs/images/runtimes.svg" alt="The same configuration gives the same results in the moldette command, the moldette-sidecar HTTP server, the Rust and Kotlin libraries and the browser playground.">
</picture>

<details open>
<summary><b>HTTP</b> - from any language, as a sidecar</summary>

Run the sidecar next to your application and send it records from any language:

```bash
cargo install moldette-sidecar
moldette-sidecar order.yaml

# in another terminal
curl --data-binary @orders.ndjson http://127.0.0.1:8095/v1/process
```

There is also a container image, `ghcr.io/charminggroot/moldette-sidecar`. The
[sidecar guide](https://github.com/CharmingGroot/moldette/blob/main/docs/SIDECAR.md) covers Kubernetes, metrics and serving
several configurations.

</details>

<details>
<summary><b>Rust</b> - as a library</summary>

Add it with `cargo add moldette`. You can share one pipeline between threads.

```rust
use moldette::{Context, Pipeline};
use moldette::config::{Config, Registry};

let specs = Config::from_yaml(yaml)?.build(&Registry::new())?;
let pipeline = Pipeline::from_specs(&specs)?;
for response in pipeline.process_iter(records, &Context::default()) {
    // Ok, Malformed, MissingRequired or Emptied
}
```

To add your own ops or input formats, register them in the `Registry`
([how](https://github.com/CharmingGroot/moldette/blob/main/docs/CONFIGURATION.md#formats-and-ops-registered-by-programs)).

If you build for musl and use several threads, set a global allocator. The
[crate documentation](https://docs.rs/moldette) explains why.

</details>

<details>
<summary><b>Kotlin and Java</b> - as a library on the JVM</summary>

Add `io.github.charminggroot:moldette` from Maven Central. It needs Java 17 or
later.

```kotlin
val specs = Config.fromYaml(yaml).build(Registry())
val pipeline = Pipeline.fromSpecs(specs)
val response = pipeline.process(record)
```

Your own ops and input formats go in the `Registry`, as in Rust.

It gives the same results as the Rust version, except that it rejects a few
regular expressions. They are listed in the [Kotlin README](https://github.com/CharmingGroot/moldette/blob/main/kotlin/README.md).
Expressions work only in the Rust version for now.

</details>

<details>
<summary><b>Claude Code</b> - a plugin that helps you write configurations</summary>

The [plugin](https://github.com/CharmingGroot/moldette/tree/main/plugins/moldette) helps you write a configuration from sample
records and find out why a field is empty:

```text
/plugin marketplace add CharmingGroot/moldette
/plugin install moldette@moldette
```

</details>

## What it supports

| | |
|---|---|
| Input | JSON, CSV and other delimited text, `key=value` pairs, and anything a regular expression can read. One format can be nested in a field of another. |
| Operations | trim, split, extract, replace, change case, look up in a table, classify by pattern, parse timestamps, combine fields |
| Expressions (experimental) | calculate a value from several fields, like `round(float(price) * int(quantity), 2)`, with types checked before the first record |
| Missing values | try several fields in order, then a fallback, a default or a constant |
| Conditions | apply a rule only when other fields equal a text, match a pattern, exist or hold a number above or below a limit |
| Classification | find the first of many patterns and conditions that applies, and fill several fields from it, such as a code, a category and a level |
| Types | string, int, float, bool, timestamp, IP address, and lists of them |
| Regular expressions | the syntax of the Rust `regex` crate, in linear time. Look-around and backreferences work too once you set a [step limit](https://github.com/CharmingGroot/moldette/blob/main/docs/CONFIGURATION.md#backtrack_steps). |
| Encodings | UTF-8, EUC-KR, Shift_JIS and the rest of the WHATWG Encoding Standard |

## Performance

`moldette run` 0.17.0 with three of the [example configurations](https://github.com/CharmingGroot/moldette/tree/main/examples/configs). Each
input is 524 MB and the output goes to `/dev/null`.

| Input | Records | Threads | Time | Throughput | Records per second | Peak memory |
|---|---:|---:|---:|---:|---:|---:|
| nginx access log (`access-log`) | 3,859,650 | 10 | 0.99 s | 528 MB/s | 3,889,000 | 56 MiB |
| | | 1 | 8.46 s | 62 MB/s | 456,000 | 11 MiB |
| JSON array of orders (`json-api`) | 1,950,920 | 10 | 1.23 s | 427 MB/s | 1,588,000 | 12 MiB |
| | | 1 | 4.28 s | 123 MB/s | 456,000 | 8 MiB |
| CSV order lines (`csv-export`) | 8,091,958 | 10 | 1.16 s | 451 MB/s | 6,955,000 | 28 MiB |
| | | 1 | 9.50 s | 55 MB/s | 852,000 | 6 MiB |

The figures are medians of ten runs on an Apple M4 with 10 cores (4 performance
and 6 efficiency) under macOS. The access log is a sample of 51,462 lines
repeated, and the orders and order lines are generated. Every record comes out
`ok`. Other inputs, rules and machines give other figures.

## When to use something else

- Your rules need a full scripting language. [Expressions](https://github.com/CharmingGroot/moldette/blob/main/docs/CONFIGURATION.md#expressions)
  calculate the value of a field, but they have no loops or variables. Anything
  beyond them goes into an op you register from Rust or Kotlin.
- You need to join, aggregate, deduplicate or split records. moldette looks at
  one record at a time.
- You want one tool that also fetches and stores the data. moldette reads files,
  standard input or HTTP requests and writes JSON Lines.

## Documentation

- [Configuration guide](https://github.com/CharmingGroot/moldette/blob/main/docs/CONFIGURATION.md), with an example of each
  format and operation
- [Troubleshooting](https://github.com/CharmingGroot/moldette/blob/main/docs/TROUBLESHOOTING.md), for empty fields and
  `moldette check` messages
- [Sidecar guide](https://github.com/CharmingGroot/moldette/blob/main/docs/SIDECAR.md)
- [Example configurations](https://github.com/CharmingGroot/moldette/tree/main/examples/configs) for an nginx access log,
  syslog, a JSON API response, a CSV export and events of several types
- [Rows from your own reader](https://github.com/CharmingGroot/moldette/tree/main/examples/reader-rows), for a program that
  already reads its CSV files and uses only the mapper and resp layers
- [Specification](https://github.com/CharmingGroot/moldette/tree/main/specification), the exact behavior of every key, with the
  test cases that the Rust and Kotlin versions both pass
- [Plan](https://github.com/CharmingGroot/moldette/blob/main/docs/PLAN.md)

## Project status

moldette is at 0.x and has one maintainer. Minor releases can change the
configuration format, the output and the API. Patch releases don't. The Rust
crates need Rust 1.88 or later.
[Compatibility](https://github.com/CharmingGroot/moldette/blob/main/docs/COMPATIBILITY.md) says what version 1.0 will keep.

Release binaries and images are signed with build provenance, which you can
check:

```bash
gh attestation verify moldette-cli-0.23.0-x86_64-unknown-linux-musl.tar.gz -R CharmingGroot/moldette
```

## Contributing

Bug reports and ideas are welcome in
[issues](https://github.com/CharmingGroot/moldette/issues), in English or Korean.
Please wait until an issue is assigned to you before opening a pull request.
[CONTRIBUTING.md](https://github.com/CharmingGroot/moldette/blob/main/CONTRIBUTING.md) has the details. For vulnerabilities, see
[SECURITY.md](https://github.com/CharmingGroot/moldette/blob/main/SECURITY.md).

## License

[Apache-2.0](https://github.com/CharmingGroot/moldette/blob/main/LICENSE)
