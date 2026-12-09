# moldette for Kotlin

A Kotlin implementation of the moldette libraries for the JVM, in progress.
The modules match the Rust crates in `../rust/crates` one to one and depend on
each other in the same direction:

    moldette -> config -> parser, mapper, resp -> core
    spec -> core
    parser, mapper -> regex

The Rust implementation is the reference, and both run the cases in
`../specification/conformance` (#158). Every module is ported.

The build uses JDK 21 and produces Java 17 bytecode:

```bash
./gradlew build
```

## Regular expressions

Configurations write regular expressions in the syntax of the Rust `regex`
crate. The `regex` module, which has no Rust counterpart, parses that syntax
as `regex-syntax` does and writes an RE2/J pattern with the same meaning.
Classes and case-insensitive matching use the Unicode tables of the
`regex-syntax` version locked in `../rust/Cargo.lock`, kept in
`../specification/reference-cases/unicode` and packaged as resources of the
`regex` module.

RE2/J cannot express some constructs the Rust crate accepts, and the Kotlin
implementation rejects them:

- a Unicode word boundary, `\b` or `\B`; write `(?-u:\b)` for an ASCII one
- the word boundaries `\b{start}`, `\b{end}`, `\b{start-half}`,
  `\b{end-half}`, `\<` and `\>`
- `^` and `$` with both the `m` and `R` flags
- a repetition count above 1000

`../specification/reference-cases/regex.tsv` holds the matches of the Rust
crate that the tests compare with. After a change of the locked
`regex-syntax` version, write the tables and the cases again from `../rust`:

```bash
python3 ../specification/reference-cases/unicode/generate_unicode_tables.py ~/.cargo/registry/src/*/regex-syntax-<version>/src ../specification/reference-cases/unicode/unicode.bin
```

```bash
cargo run -p moldette-reference-cases -- regex > ../specification/reference-cases/regex.tsv
```

## Conversions

The mapper converts text to schema types as the Rust implementation does:
integers and floats in the grammar of Rust `str::parse`, IP addresses as
`IpAddr::from_str` reads them, and timestamps as RFC 3339 is read by the
`time` crate, with offsets up to 23:59. `trim` removes the Unicode White_Space
characters, as Rust `str::trim` does. The JVM parsers accept other text, such
as non-ASCII digits and host names, so they are not used directly.
`../specification/reference-cases/mapper.tsv` holds the conversions of the
Rust mapper that the tests compare with; write it again from `../rust` with:

```bash
cargo run -p moldette-reference-cases -- mapper > ../specification/reference-cases/mapper.tsv
```

## Timestamp formats

`timestamp` formats use the version 2 format description syntax of the Rust
`time` crate. The mapper parses that syntax, reads the text and puts the date
together as `time` 0.3.55 does without its `large-dates` feature: over the
UTF-8 bytes of the text, with years from -9999 to 9999 and offsets up to
25:59:59, written as RFC 3339 only up to 23:59.
`../specification/reference-cases/timestamp.tsv` holds the formats the
Rust mapper accepts and the times it reads; write it again from `../rust`
with:

```bash
cargo run -p moldette-reference-cases -- timestamp > ../specification/reference-cases/timestamp.tsv
```

## JSON records

The parser reads JSON records with jackson-core and takes in the records
serde_json takes in for the Rust implementation: one object per record, no
limit on nesting or on the length of numbers and strings, and no lone
surrogate escape in a key it reads or a string it returns. One difference
remains: jackson-core rejects a lone surrogate escape in any object key,
while serde_json checks only the keys it reads, so a record with such a key
inside a value no path reads is malformed in Kotlin only. The reason of a
malformed record differs between the two parsers and is not compared by the
conformance cases.
`../specification/reference-cases/parser.tsv` holds the records of the
Rust parser that the tests compare with; write it again from `../rust` with:

```bash
cargo run -p moldette-reference-cases -- parser > ../specification/reference-cases/parser.tsv
```

## JSON responses

`spec` writes responses, values and explain output as `moldette-spec` writes
them with serde_json: `JsonResponse`, `JsonValue` and `JsonExplain` give the
same JSON text, including the shortest digits of floats in the notation of
ryu (`1e+16`, `0.00001`, `1e-6`), Rust's text of IPv6 addresses and RFC 3339
text only for timestamps Rust can write that way. A lone surrogate, which a
Rust string cannot hold, is written as a `\u` escape. `parse` of the Rust
`rfc3339` module is `Timestamp.parseRfc3339` in `core`, which the mapper also
uses. `../specification/reference-cases/spec.tsv` holds the JSON text of the
Rust crate that the tests compare with; write it again from `../rust` with:

```bash
cargo run -p moldette-reference-cases -- spec > ../specification/reference-cases/spec.tsv
```

## Configurations

`config` reads YAML with snakeyaml-engine and JSON with jackson-core into the
model the Rust implementation reads with yaml-rust2 and serde_json, and gives
the same specs, check report, lineage and `sha256:` digest. Load errors have
the same kind, key path and position. snakeyaml-engine places some nodes
elsewhere than yaml-rust2, so the reader moves the positions to where
yaml-rust2 reports them: after an anchor or a tag, at the next token for an
empty node, at the `:` after the first key of a block mapping and at the
first content line of a block scalar. It also follows yaml-rust2 where the
two readers accept different text: a byte order mark after the one skipped
at the start is part of the first key, and a syntax error one token after a node in a flow collection is
reported before an anchor or a tag on that node. The message and position of
a syntax error come from each reader and differ. A JSON number that is not a
64-bit integer keeps the text Rust writes for an `f64` with `{:?}`.

Two differences follow from the JVM types. `max_items` and the `index` of
`split` hold an `Int`, so values above 2147483647, which the Rust
implementation takes as `usize`, are out of range. The generic `integer` of
the Rust `Arguments` is `integer` for an `Int` and `long` for a `Long`.
A `Registry` is immutable: `op` and `format` return a new registry. The
model, `Specs`, `Report` and `Lineage` hold read-only lists, so a
configuration and its specs can be shared between threads.

`../specification/reference-cases/config.tsv` holds the outcomes of the
Rust implementation for the configurations of the documentation, the examples
and the conformance cases, and for changes to their lines, that the tests
compare with; write it again from `../rust` with:

```bash
cargo run -p moldette-reference-cases -- config > ../specification/reference-cases/config.tsv
```

## Pipeline and framing

`moldette` holds `Pipeline` and the `framing` package, ported from the
`moldette` crate. The Rust crate re-exports the layer crates and the types of
`moldette-core`; Kotlin has no re-exports, so they are used from their own
packages. A `Framer` keeps the state of one stream and has no copy, and it
counts records in a `Long`. `ConformanceTest` runs the cases of
`../specification/conformance`.

`../specification/reference-cases/framing.tsv` holds how the Rust
framers split random input, whole and in chunks of three bytes, that the
tests compare with; write it again from `../rust` with:

```bash
cargo run -p moldette-reference-cases -- framing > ../specification/reference-cases/framing.tsv
```

The tests of `config` and `moldette` read files of the repository outside
`kotlin/`, such as the documentation and the conformance cases. Their test
tasks declare those files as inputs, and the cases of
`../specification/reference-cases` are copied into the test resources, so a change to them runs the tests again
instead of taking the result from the build cache.

## Benchmarks

`bench` holds JMH benchmarks of the modules on the workloads of
`../rust/benches`: the same records of the four formats, the same layer specs
and the same cases, records of 100 B, 10 KiB and 1 MiB, batches of 1 MiB and
16 MiB, and 1, 2, 4 and 8 threads (#64). Its tests check that the workloads and
specs give what the next layer expects. `check` compiles the benchmarks, and
CI does not run them. Run them on an otherwise idle machine, in the same
session as the Rust benchmarks when comparing the two:

```bash
./gradlew :bench:jmh
```

`bench/build/results/jmh/results.json` holds the sampled time of each case.

## Dependencies

Runtime dependencies are listed with their licenses in the convention plugin
under `build-logic`, and `check` fails on any other. Every artifact the build
resolves is pinned by checksum in `gradle/verification-metadata.xml`. After a
dependency change, write it again from an empty Gradle home, so that it lists
every file a build without a cache downloads:

```bash
./gradlew -g "$(mktemp -d)" --no-configuration-cache --write-verification-metadata sha256 build
```

## Publishing

The library modules are published to Maven Central as
`io.github.charminggroot:moldette-<module>`, the facade as
`io.github.charminggroot:moldette`; `bench` is not published. A
`kotlin-vX.Y.Z` tag that matches `version` in `gradle.properties` runs
`.github/workflows/kotlin-release.yml`, which signs and publishes the modules
once the `maven-central` environment is approved (#158).
`./gradlew publishToMavenLocal` writes the same files to the local Maven
repository, unsigned for a snapshot version.

Once a version is on Maven Central, `offline_bundle.py` writes the zip
attached to its GitHub release:

```bash
python3 offline_bundle.py <version> moldette-kotlin-<version>-offline.zip
```

## Offline use

A build without access to Maven Central reads moldette from a repository
manager, such as Nexus or Artifactory, that proxies Maven Central, or from the
offline zip attached to each `kotlin-vX.Y.Z` GitHub release. The zip holds a
Maven repository under `repository/` with the moldette modules, their runtime
dependencies and the parent POMs and BOMs these declare, each with its `.asc`
signature where Maven Central has one, and `SHA256SUMS`. Upload `repository/`
to the repository manager, or read it from a directory:

```kotlin
repositories {
    maven { url = uri("file:///opt/moldette/repository") }
}
```
