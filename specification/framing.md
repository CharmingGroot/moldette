# Framing

Status: Draft\
Version: 0.11\
Date: 2026-12-11

## Scope

This document defines how an input stream is decoded and split into raw
records before the parser reads each one: by lines, by multi-line records with
a start pattern, or by JSON values.

## Out of scope

How a program or a command chooses the way of splitting, reads the input or
decompresses it. What the parser does with a record, defined in `parser.md`.

## Terminology

- **line**: the bytes up to a line feed, without the line feed and without a
  carriage return just before it. The bytes after the last line feed form a
  last line when there are any.
- **chunk**: a part of the input as it arrives. A chunk may end anywhere, even
  inside a UTF-8 sequence, and decoding and splitting MUST NOT depend on where
  chunks end.
- **record limit**: the largest record, in bytes of UTF-8 text; 16 MiB
  (16777216 bytes) unless the caller gives another.
- **invalid sequence**: a maximal subpart of an ill-formed UTF-8 byte sequence,
  as defined by Unicode, Section 3.9, and found by the UTF-8 decoder of the
  [WHATWG Encoding Standard]; a sequence cut by the end of the input is one
  invalid sequence.

## Decoding

The input is decoded as UTF-8 before it is split. A byte order mark (U+FEFF)
at the start of the input is dropped; one anywhere else is kept. The caller
chooses what happens to an invalid sequence:

| Choice | Result |
|---|---|
| `error` | splitting stops with the error "not valid UTF-8"; the default |
| `replace` | the sequence is replaced with U+FFFD and splitting goes on |

With `replace`, an implementation MUST report the number of sequences replaced
so far to the caller. The number is not part of any record.

The text decoded before an invalid sequence is split before the error is
reported, so the records it completes are kept and an error it causes, such as
a record over the limit, is reported first.

## Lines

Each line is one record, an empty line included.

## Multi-line records

A start pattern, a regular expression (`syntax/regex.md`), decides where a
record starts. A line in which the pattern matches anywhere starts a record,
and each following line in which it does not match is appended to that record
after a line feed. A line before the first match starts a record of its own.
The record ends when the next record starts or the input ends.

A start pattern that does not compile fails before any input is read.

## JSON values

The input is a sequence of JSON values separated by JSON whitespace, and each
value is one record. When the input is a single top-level array, each element
of the array is one record instead. Only the boundaries of the values are
found; their content is left to the parser.

## Errors

Splitting stops at the first error, which names the record it occurred in,
counted from 1. Every later call reports the same error. The records before it
are kept.

| Error | When |
|---|---|
| not valid UTF-8 | the input holds an invalid sequence, with `error` |
| too long | a record, or a line while it is read, is longer than the record limit |
| unexpected JSON | a byte that cannot appear between JSON values, or a closing bracket that does not match the open one |
| unterminated JSON | the input ends inside a JSON value or array |

`reference-cases/framing.tsv` holds how the reference implementation splits
random inputs, whole and in chunks of three bytes; it decides the cases this
document leaves open.

[WHATWG Encoding Standard]: https://encoding.spec.whatwg.org/#utf-8-decoder
