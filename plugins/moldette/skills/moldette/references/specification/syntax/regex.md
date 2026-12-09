# Regular expressions

Status: Draft\
Version: 0.9\
Date: 2026-12-10

## Scope

This document defines the regular expressions of a configuration: the
`pattern` of the `regex` format, the patterns of the `extract` and `classify`
ops, and the start pattern of multi-line records.

## Out of scope

How an implementation compiles or runs a pattern.

## Syntax and matching

A pattern is written and matched as the Rust `regex` crate 1.13.2 does, with
the syntax parsed by `regex-syntax` 0.8.12 ([regex syntax]). In short:

- The text is searched, so a pattern matches anywhere unless it is anchored
  with `^`, `$`, `\A` or `\z`.
- Among matches at the same start, the first alternative in the pattern wins
  (leftmost-first), as in Perl.
- Classes such as `\w`, `\d`, `\s`, `.` and `\p{Greek}`, and case-insensitive
  matching, are Unicode-aware unless the `u` flag is turned off, such as
  `(?-u:\w)`.
- Lookaround, backreferences and atomic groups are not part of the syntax,
  and a pattern that uses them MUST be rejected.

The Unicode classes and case folding are those of Unicode 16.0.0, as tabled by
`regex-syntax` 0.8.12. `../reference-cases/unicode/unicode.bin` holds those
tables, written by `generate_unicode_tables.py` next to it, which defines the
format of the file.

## Linear time

Matching a pattern against a text MUST take time that grows linearly with the
length of the text, for every pattern and text. An implementation MUST NOT
use a backtracking engine whose time can grow faster.

## Limits

An implementation MAY reject a pattern that the reference implementation
accepts, such as one too large to compile within its limits, with a
configuration error (`../README.md`). It MUST NOT match it differently.

## Reference cases

`../reference-cases/regex.tsv` holds patterns, texts and the matches and
capture groups the reference implementation finds; it decides the cases this
document leaves open.

[regex syntax]: https://docs.rs/regex/1.13.2/regex/#syntax
