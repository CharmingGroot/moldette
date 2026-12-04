# moldette for Kotlin

A Kotlin implementation of the moldette libraries for the JVM, in progress.
The modules match the Rust crates in `../rust/crates` one to one and depend on
each other in the same direction:

    moldette -> config -> parser, mapper, resp -> core
    spec -> core

The Rust implementation is the reference, and both run the cases in
`../conformance` (#158). The modules are ported one at a time, starting with
`core`; the others hold no code yet.

The build uses JDK 21 and produces Java 17 bytecode:

```bash
./gradlew build
```
