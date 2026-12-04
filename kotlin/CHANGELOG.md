# Changelog

Changes of the Kotlin implementation. Its versions are separate from those of
the Rust crates, which are listed in `../rust/CHANGELOG.md`.

## Unreleased

### Added

- `core`: the contract types of the layers, ported from `moldette-core`:
  `Value`, `Timestamp`, `Context`, `FieldRecord`, `Mapped`, `Response`,
  `Malformed`, `StatusCounts`, `OutputSchema`, `Field`, `Type`, the `Explain`
  types, `SpecException` and `validateFieldNames` (#158).
