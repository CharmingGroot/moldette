# Compatibility

What stays the same from version 1.0 until 2.0, and what can change. Until 1.0,
a minor release can change any of it.

A configuration that works with 1.0 works with every later 1.x release and
gives the same responses. A program that builds against `moldette` 1.0 builds
against every later 1.x release.

## What a release can do

| Release | Can |
|---|---|
| patch, 1.2.0 to 1.2.1 | fix defects and update dependencies |
| minor, 1.2 to 1.3 | also add keys, ops, formats, field types, options and API, and raise the minimum Rust version |
| major, 1.x to 2.0 | also change or remove what this document covers |

## What is covered

| Part | Stays the same |
|---|---|
| Configuration | every key and value accepted, and the responses it gives |
| Response as JSON | the four values of `status`, and the names and meaning of the members |
| `moldette` command | commands, options, exit statuses, and the output of `run` |
| `moldette-sidecar` | paths, headers, status codes, options, and the names and labels of the metrics |
| Rust API | everything in the documentation of the crate `moldette`, and its features |

New members can appear in a response, and new metrics and labels in the output
of `/metrics`. Read a response by the names you need, and ignore the others.

In Rust, a new field type adds a variant to `Type` and to `Value`. Both are
`#[non_exhaustive]`, so a `match` needs a `_` arm. `Response` has four
variants, one per status, and gets no others.

The crates of a release belong together. A program that uses several of them,
such as `moldette` and `moldette-spec`, needs the same version of each.

The [specification](../specification/README.md) defines the behavior. When
moldette differs from it, moldette is fixed, in a patch release as well. When
the specification itself gives a poor result, the rule changes only in 2.0, or
behind a new key that is off by default.

## What is not covered

- Expressions (`expr`, and `when` as a text), while they are marked
  experimental
- The text of messages, and the line and column they name
- The output of `moldette explain`, `moldette check` and `moldette test`, apart
  from the exit status
- The warnings of `moldette check`: a minor release can add some. A warning
  does not reject a configuration
- The digest of a configuration, which a minor release can compute in another
  way
- The names of `tracing` spans and events
- Items hidden from the Rust documentation, and the crate `moldette-expr`
- Speed and memory use

Three kinds of data come from outside and can change a result in a minor
release: the Unicode tables behind `\w` and letter case, the time zone database
behind `time_zone`, and the encoding tables behind `--encoding`.

A vulnerability can require an incompatible change, such as a lower limit. The
changelog then says so first.

## Deprecation

A key, an option or an API that is to be removed keeps working until 2.0.
`moldette check` warns about a deprecated key, the Rust compiler about a
deprecated API, and the changelog names the replacement.

## Kotlin

The Kotlin library has version numbers of its own. Two implementations of the
same specification version give the same responses to the same configuration
and input.
