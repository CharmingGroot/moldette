# Regular expressions

Status: Draft\
Version: 0.22\
Date: 2026-12-24

## Scope

This document defines the regular expressions of a configuration: the
`pattern` of the `regex` format, the patterns of the `extract`, `replace` and
`classify` ops, the `matches` pattern of a condition (`../mapper.md`), the
patterns of expressions (`../expression.md`), and the start pattern of
multi-line records.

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
  and a pattern that uses them MUST be rejected, unless the configuration
  allows them (Backtracking patterns).
- A repetition applied to a repetition without a group, such as `a++`, `a*+`,
  `a?+`, `a{2}+` or `a**`, MUST be rejected. The `regex` crate reads it as a
  repetition of a repetition, while other engines read `a++` as a possessive
  repetition that matches differently. `(a+)+` and the lazy `a+?` are allowed.
  With backtracking patterns allowed, `+` after a repetition is possessive,
  and `a**` is still rejected.

The Unicode classes and case folding are those of Unicode 16.0.0, as tabled by
`regex-syntax` 0.8.12. `../reference-cases/unicode/unicode.bin` holds those
tables, written by `generate_unicode_tables.py` next to it, which defines the
format of the file.

## Bounded time

Matching a pattern against a text MUST take time that grows linearly with the
length of the text, for every pattern and text. An implementation MUST NOT
use a backtracking engine whose time can grow faster, except for the patterns
of the next section, whose time has a fixed bound instead.

## Backtracking patterns

A `limits.backtrack_steps` above 0 allows the constructs that a linear-time
engine cannot match (#196). Without the key, or with 0, they are rejected.
The key does not change how any other pattern is matched.

| Construct | Matches |
|---|---|
| `(?=e)`, `(?!e)` | the empty text where `e` matches, or does not match, the text that follows |
| `(?<=e)`, `(?<!e)` | the empty text where `e` matches, or does not match, a text that ends there; `e` may have any width, and the shortest text is tried first |
| `\1`, `\g1`, `\k<name>`, `\k'name'`, `\k{name}` | the text that the group matched last; nothing when the group has not matched. With the `i` flag, letters compare by simple case folding |
| `(?>e)` | what `e` matches first, without trying another way to match `e` later |
| `e*+`, `e++`, `e?+`, `e{n,m}+` | as `(?>e*)`, `(?>e+)`, `(?>e?)` and `(?>e{n,m})` |

In a pattern with one of them:

- The ways to match are tried in the order of the pattern, as in Perl, and the
  first one that matches is the match.
- A lookaround is atomic. The groups inside a positive one keep what they
  matched, and the groups inside a negative one have no match.
- A repetition without an upper count ends after an iteration that matches the
  empty text.
- A reference to a group the pattern does not have, and any construct of other
  engines not listed here, such as a conditional or a recursive call, is an
  error of the kind `syntax`.

A search tries the pattern at each position in turn. A position whose character
cannot start a match takes one step, when the pattern shows which characters
can. A search that has taken 2,000 steps starts to remember the instructions and the
positions from which the rest of the pattern fails, or from which a lookaround
or an atomic group without capture groups ends, and does not try them again.
This changes the steps and never the match: a search for a pattern without
backreferences, unbounded look-behind and repetitions of what can match the
empty text then takes steps about in proportion to the length of the text.

Matching takes steps: each instruction of the compiled pattern and each
character looked at is one. An implementation MUST count the steps that
`../reference-cases/backtrack.tsv` gives, so that the same texts reach the
limit everywhere. One record of a `regex` parser, one run of an
op on one text, one run of a classifier, one test of a condition, and one call
of a function of an expression, MUST
take at most `backtrack_steps` steps, over all matches of a `replace` and all
patterns of a `classify` or a classifier. When they run out:

- a record read with the `regex` format is `malformed`
- an op gives no value, so a `classify` does not go on to its next rule or to
  its `default`
- a classifier gives no field (`../mapper.md`)
- a condition does not hold
- a function of an expression fails (`../expression.md`)

## Limits

The top-level `limits` section of a configuration sets the limits of its
patterns (#193). The size and cache keys are in the unit of their name, MiB or
KiB, and each key is optional.

| Key | Default | Limits |
|---|---|---|
| `regex_size_mib` | 10 | the compiled size of each pattern |
| `regex_size_kib` | | the same limit in KiB, an integer from 1 (#332) |
| `regex_cache_mib` | 2 | the cache of the matching automaton of each pattern of the `regex` format, the `extract` op and the `matches` of a condition, kept by each thread |
| `classify_cache_mib` | 32 | the cache of the matching automaton of the patterns of each `classify` op and each classifier, kept by each thread |
| `backtrack_steps` | 0 | the steps of the patterns that need backtracking (Backtracking patterns) |

`regex_size_mib` and `regex_size_kib` together are a configuration error. A
pattern larger than the limit is a configuration error of the kind `limit`. An
implementation MAY apply it as well to patterns of a `classify` op or a
classifier that it compiles together (#316). The cache limits change how fast
a pattern matches, never what it matches. An implementation whose engine has
no such cache MUST accept the cache keys and MAY ignore them.

An implementation MAY reject a pattern that the reference implementation
accepts, such as one too large to compile within its limits, with a
configuration error (`../README.md`). It MUST NOT match it differently.

## Errors

A rejected pattern is a configuration error of one of these kinds (#194):

| Kind | Pattern |
|---|---|
| `syntax` | not valid in the syntax above |
| `look_around` | look-ahead or look-behind, such as `foo(?=bar)` |
| `backreference` | a backreference: `\1`, `\g1`, `\k<name>`, `\k'name'` or `\k{name}` |
| `atomic_group` | an atomic group, `(?>...)` |
| `nested_repetition` | a repetition applied to a repetition without a group |
| `limit` | a pattern beyond a limit of the implementation (Limits) |
| `capture_groups` | a pattern of an `extract` op or function without exactly one capture group (#335) |

The kind of a pattern with one of these problems is the same in every
implementation; the message is not. When a pattern has more than one problem,
an implementation MAY report any of their kinds. The kinds `look_around`,
`backreference` and `atomic_group`, and `nested_repetition` for a possessive
repetition, are those of a configuration without `backtrack_steps`.

## Patterns that can match the empty text

The pattern of a `replace` op MUST be rejected when it can match the empty
text (#209). Whether a pattern can is decided on its syntax, without regard
to the text or to what its assertions require:

- An empty pattern, a group or item that only sets flags, such as `(?i)`, and
  an assertion, such as `^`, `$` or `\b`, can.
- A literal, `.` and a class cannot, a class that matches no character, such
  as `[^\s\S]`, included.
- A repetition can when its minimum count is zero, as in `a*`, `a?` and
  `a{0,3}`, or when the expression it repeats can.
- A lookaround can, and a backreference can when its group can.
- A group can when its expression can, a concatenation when each of its parts
  can, and an alternation when one of its branches can, as in `a|`.

So `\b\w+\b` cannot, and `[^\s\S]*` and `(?:a|b*)c?` can.

## Patterns that match every text

Whether the checks of `../configuration.md` take a pattern for one that
matches every text is decided on its syntax as well (#324). It does when it is
accepted without `backtrack_steps` and matches the empty text at the start of
every text or at the end of every text:

- An empty pattern, an item that only sets flags and a repetition whose
  minimum count is zero match it at both places.
- `^` and `\A` match it at the start, and `$` and `\z` at the end, with every
  flag. No other assertion does.
- A repetition with a higher minimum count and a group match it where their
  expression does, a concatenation where each of its parts does, and an
  alternation where one of its branches does.

So `.*`, `^.*`, `.*$` and `disk|` match every text. `^.*$` does not, as `.`
matches no line feed, and neither do `^$` and `\b`. Another pattern that
matches every text, such as `(?s)^.*$`, is not taken for one.

## Reference cases

`../reference-cases/regex.tsv` holds patterns, the kind of the error for a
rejected one, whether an accepted one can match the empty text or matches every
text, texts, and the matches and capture groups the reference implementation
finds; it decides the cases this document leaves open.
`../reference-cases/backtrack.tsv` holds the same for backtracking patterns,
with the steps of the search for the first match.

[regex syntax]: https://docs.rs/regex/1.13.2/regex/#syntax
