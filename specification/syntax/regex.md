# Regular expressions

Status: Draft\
Version: 0.10\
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
- A repetition applied to a repetition without a group, such as `a++`, `a*+`,
  `a?+`, `a{2}+` or `a**`, MUST be rejected. The `regex` crate reads it as a
  repetition of a repetition, while other engines read `a++` as a possessive
  repetition that matches differently. `(a+)+` and the lazy `a+?` are allowed.

The Unicode classes and case folding are those of Unicode 16.0.0, as tabled by
`regex-syntax` 0.8.12. `../reference-cases/unicode/unicode.bin` holds those
tables, written by `generate_unicode_tables.py` next to it, which defines the
format of the file.

## Linear time

Matching a pattern against a text MUST take time that grows linearly with the
length of the text, for every pattern and text. An implementation MUST NOT
use a backtracking engine whose time can grow faster.

## Limits

The top-level `limits` section of a configuration sets the limits of its
patterns, in MiB (#193). Each key is optional.

| Key | Default | Limits |
|---|---|---|
| `regex_size_mib` | 10 | the compiled size of each pattern, and of the patterns of a `classify` op together |
| `regex_cache_mib` | 2 | the cache of the matching automaton of each pattern of the `regex` format and the `extract` op, kept by each thread |
| `classify_cache_mib` | 32 | the cache of the matching automaton of the patterns of each `classify` op, kept by each thread |

A pattern larger than `regex_size_mib` is a configuration error of the kind
`limit`. The cache
limits change how fast a pattern matches, never what it matches. An
implementation whose engine has no such cache MUST accept the cache keys and
MAY ignore them.

An implementation MAY reject a pattern that the reference implementation
accepts, such as one too large to compile within its limits, with a
configuration error (`../README.md`). It MUST NOT match it differently.

## Errors

A rejected pattern is a configuration error of one of these kinds (#194):

| Kind | Pattern |
|---|---|
| `syntax` | not valid in the syntax above |
| `look_around` | look-ahead or look-behind, such as `foo(?=bar)` |
| `backreference` | a backreference, such as `(\w+) \1` |
| `atomic_group` | an atomic group, `(?>...)` |
| `nested_repetition` | a repetition applied to a repetition without a group |
| `limit` | a pattern beyond a limit of the implementation (Limits) |

The kind of a pattern with one of these problems is the same in every
implementation; the message is not. When a pattern has more than one problem,
an implementation MAY report any of their kinds.

## Reference cases

`../reference-cases/regex.tsv` holds patterns, the kind of the error for a
rejected one, texts, and the matches and capture groups the reference
implementation finds; it decides the cases this
document leaves open.

[regex syntax]: https://docs.rs/regex/1.13.2/regex/#syntax
