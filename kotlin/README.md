# moldette for Kotlin

The moldette libraries for the JVM, for Kotlin and Java programs. A
configuration gives the same responses here as in the Rust crates and the
`moldette` command, apart from the differences listed below.

## Quick start

Add the library from Maven Central. It needs Java 17 or later.

```kotlin
dependencies {
    implementation("io.github.charminggroot:moldette:0.9.0")
    // JSON output of responses; optional
    implementation("io.github.charminggroot:moldette-spec:0.9.0")
}
```

With the `order.yaml` of the [README](../README.md#quick-start):

```kotlin
import io.github.charminggroot.moldette.Pipeline
import io.github.charminggroot.moldette.config.Config
import io.github.charminggroot.moldette.config.Registry
import io.github.charminggroot.moldette.core.Response
import io.github.charminggroot.moldette.spec.JsonResponse
import java.io.File

val specs = Config.fromYaml(File("order.yaml").readText()).build(Registry())
val pipeline = Pipeline.fromSpecs(specs)

when (val response = pipeline.process("""{"id":"A-1","status":"paid","total":25.5}""")) {
    is Response.Ok -> println(response.mapped.get("total")) // Float(value=25.5)
    is Response.MissingRequired -> println("no value for ${response.fields}")
    is Response.Malformed -> println(response.malformed.reason)
    is Response.Emptied -> println("not converted: ${response.fields.map { it.name }}")
}

println(JsonResponse(pipeline.process("""{"id":"A-3","total":"n/a"}""")).toJson())
// {"status":"missing_required","fields":["total"],"emptied":["total"],"emptied_by":{"total":"type"}}
```

The same in Java:

```java
var specs = Config.fromYaml(Files.readString(Path.of("order.yaml"))).build(new Registry());
var pipeline = Pipeline.fromSpecs(specs);
if (pipeline.process("{\"id\":\"A-1\",\"total\":25.5}") instanceof Response.Ok ok) {
    System.out.println(ok.getMapped().get("total"));
}
```

A `Pipeline` can be shared between threads. `processIter` processes many
records and reuses its buffers. A configuration that cannot be read or built
throws a `LoadException` with the key path of the value.

The [configuration guide](../docs/CONFIGURATION.md) describes the keys, and
[Offline use](#offline-use) a build without access to Maven Central.

## Modules

The modules match the Rust crates in `../rust/crates` one to one and depend on
each other in the same direction:

    moldette -> config -> parser, mapper, resp -> core
    spec -> core
    config, parser, mapper -> regex -> core

Version 0.9.0 implements the specification 0.20 in `../specification`. The
Rust implementation is the reference implementation, and both run the cases in
`../specification/conformance` (#158, #197).

The Kotlin version on `main` implements the specification 0.21 and has no
expressions yet (#341). CI builds it with the specification and the documents of
the tag `v0.21.0`. To do the same in a clean checkout, run:

```bash
rm -r specification docs && git checkout v0.21.0 -- specification docs
```

The build uses JDK 21 and produces Java 17 bytecode:

```bash
./gradlew build
```

The behavior both implementations follow is defined in `../specification`.
The sections below list how the Kotlin modules meet it and where they differ.
Each module compares itself with the cases of
`../specification/reference-cases`, which its tests read as resources; that
directory's README gives the command that writes each file again.

## Regular expressions

The `regex` module, which has no Rust counterpart, parses the syntax of
`../specification/syntax/regex.md` as `regex-syntax` does and writes an RE2/J
pattern with the same meaning, using the Unicode tables of
`../specification/reference-cases/unicode`, packaged as resources of the
module. RE2/J cannot express some constructs the Rust crate accepts, and the
Kotlin implementation rejects them, except in a pattern that needs
backtracking:

- a Unicode word boundary, `\b` or `\B`; write `(?-u:\b)` for an ASCII one
- the word boundaries `\b{start}`, `\b{end}`, `\b{start-half}`,
  `\b{end-half}`, `\<` and `\>`
- `^` and `$` with both the `m` and `R` flags
- a repetition count above 1000

Of the `limits` section, `backtrack_steps` is applied as in Rust, and
`regex_size_mib` or `regex_size_kib` bounds the patterns that need it. The
other patterns run on RE2/J, which has no matching cache and whose own limits,
such as the repetition count above, decide which of them it rejects.
`BacktrackRegex` runs the patterns that need backtracking. It counts the same
steps as the Rust implementation and remembers the same failures (#196).

The `regex` parser format runs a pattern on `OnePassMatcher` when the pattern
is anchored at both ends, with `^` and `$` or `\A` and `\z`, and the next
character or the end of the text decides every branch, the conditions of Go's
one-pass matcher. The matcher finds the match and its capture groups in one
scan, where RE2/J runs its NFA twice for a match with capture groups. Other
patterns run on RE2/J (#181).

## Conversions and timestamps

The JVM parsers of numbers, addresses and dates accept other text than
`../specification/syntax/values.md` and `../specification/syntax/timestamps.md`
allow, such as non-ASCII digits and host names, so the mapper reads that text
itself. `timestamp` formats are parsed and read by the mapper as well.
`Timestamp.parseRfc3339` in `core` reads RFC 3339 text for the mapper and for
callers.

`lowercase` and `uppercase` read the case mappings of
`../specification/reference-cases/unicode/case.tsv`, packaged in the `mapper`
artifact, instead of `String.lowercase`, whose Unicode version follows the JDK.

`time_zone` of the `timestamp` op uses the time zone database of the running
JDK (`ZoneRulesProvider`), so the names accepted and the offsets read follow
its version, as `../specification/syntax/timestamps.md` allows.

## JSON

The parser reads JSON records with jackson-core. jackson-core rejects a lone
surrogate escape in any object key, so a record with such a key inside a value
no path reads is malformed in Kotlin, which
`../specification/syntax/json.md` allows. `spec` writes responses, values and
explain output with `JsonResponse`, `JsonValue` and `JsonExplain`.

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
at the start is part of the first key, and a syntax error one token after a
node in a flow collection is reported before an anchor or a tag on that node.
The message and position of a syntax error come from each reader and differ.
A JSON number that is not a 64-bit integer keeps the text Rust writes for an
`f64` with `{:?}`.

The `ignored` paths of a parser section are read and checked, and they are part
of the digest. No module reports the fields a configuration does not name; the
`moldette` command does.

Two differences follow from the JVM types. `max_items` and the `index` of
`split` hold an `Int`, so values above 2147483647, which the Rust
implementation takes as `usize`, are out of range. The generic `integer` of
the Rust `Arguments` is `integer` for an `Int` and `long` for a `Long`.
A `Registry` is immutable: `op` and `format` return a new registry. The
model, `Specs`, `Report` and `Lineage` hold read-only lists, so a
configuration and its specs can be shared between threads.

## Pipeline and framing

`moldette` holds `Pipeline` and the `framing` package, ported from the
`moldette` crate. The Rust crate re-exports the layer crates and the types of
`moldette-core`; Kotlin has no re-exports, so they are used from their own
packages. A `Framer` keeps the state of one stream and has no copy, and it
counts records in a `Long`. `ConformanceTest` runs the cases of
`../specification/conformance`.

The tests of `config` and `moldette` read files of the repository outside
`kotlin/`, such as the documentation and the conformance cases. Their test
tasks declare those files as inputs, and the cases of
`../specification/reference-cases` are copied into the test resources, so a
change to them runs the tests again instead of taking the result from the
build cache.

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
