# Conformance cases

Every implementation of moldette runs these cases and must give the expected
responses. The Rust implementation in `rust/` is the reference: the expected
responses are the ones it gives, and the documents of `specification/` describe the
behavior they follow (#158).

## Layout

Each directory is one case.

| File | Content |
|---|---|
| `config.yaml` or `config.json` | the configuration |
| `input.<extension>` | the input |
| `case.json` | optional; how the input is split and processed |
| `expected.ndjson` | the response to each record, one per line |

The keys of `case.json` are:

| Key | Value | Without the key |
|---|---|---|
| `records` | `lines`, `json` or `multiline`, how the input is split into records, as by the `framing` feature of the `moldette` crate | `lines` |
| `record_start` | the regular expression that starts a record, for `multiline` | |
| `invalid_bytes` | `error` or `replace`, what happens to bytes that the encoding cannot decode (`../framing.md`) | `error` |
| `encoding` | the label of the encoding of the input (`../framing.md`) | UTF-8 |
| `reference_time` | an RFC 3339 time, the reference time of every record | no reference time |

## Running a case

1. Load the configuration. Its check must report no error; warnings are
   allowed. Build it without custom formats or ops.
2. Split the input into records as `case.json` says.
3. With a parser that has a `header`, check the first record as the header,
   which must fit, and leave it out of the next steps. Process each of the
   other records, with the reference time if there is one.
4. Write each response in the JSON form of `moldette-spec`, with the number of
   its record counted from 1, and compare it with
   the line of `expected.ndjson` at the same position. The two must have the
   same members in the same order and the same values, and a number must be
   an integer in both or in neither. The number of responses must be the
   number of lines.

A `malformed` response is compared by its status only. Its `reason` describes
the error for people and differs between implementations, such as the messages
of the JSON parsers (#158).

The lines of `expected.ndjson` are the compact JSON that the Rust
implementation writes, so the Rust runner,
`rust/crates/moldette/tests/conformance.rs`, and the Kotlin runner,
`kotlin/moldette/src/test/kotlin/io/github/charminggroot/moldette/ConformanceTest.kt`,
compare them as text.

The cases do not cover the output of `explain`, lineage or the diagnostics of
the configuration check.

## Adding a case

A pull request that adds or changes behavior adds or changes a case. Write the
configuration and the input, write the expected responses with the `moldette`
command from `rust/`, and review them before committing:

```bash
cargo run -p moldette-cli -- run ../specification/conformance/<case>/config.yaml ../specification/conformance/<case>/input.txt > ../specification/conformance/<case>/expected.ndjson
```

Give `moldette run` the options of `case.json`: `--records`, `--record-start`
and `--reference-time`.
