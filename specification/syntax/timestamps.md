# Timestamps

Status: Draft\
Version: 0.9\
Date: 2026-12-10

## Scope

This document defines the text that converts to the field type `timestamp`,
the formats of the `timestamp` op, and the text a response writes for a
timestamp.

## Out of scope

How the reference time is given to an implementation.

## Terminology

- **timestamp**: an instant with a UTC offset, kept to the nanosecond.

## RFC 3339 text

A text converts to `timestamp` when it is an RFC 3339 date-time, read as the
Rust `time` crate 0.3.55 reads it:

```text
DateTime ::= Year '-' Month '-' Day Separator Hour ':' Minute ':' Second Fraction? Offset
Fraction ::= '.' Digit+
Offset   ::= 'Z' | 'z' | ('+' | '-') OffsetHour ':' OffsetMinute
```

- `Year` is four digits and the other fields two digits. The date MUST exist,
  29 February included only in a leap year.
- `Separator` is any one byte, such as `T`, `t`, a space or `_`.
- `Hour` is 00 to 23, `Minute` 00 to 59 and `Second` 00 to 59, or 60 at
  23:59:60 UTC on the last day of a month; such a second is read as
  23:59:59.999999999 UTC, and its fraction is ignored.
- `Fraction` has one or more digits; digits after the ninth are ignored.
- `OffsetHour` is 00 to 23 and `OffsetMinute` 00 to 59. `-00:00` is the same
  as `+00:00`.

## Formats of the timestamp op

A format is written in the format description syntax, version 2, of the Rust
`time` crate 0.3.55 ([time format description]), and a text is read with it as
`time` 0.3.55 reads it without its `large-dates` feature:

- The text is read as UTF-8 bytes.
- A year is from -9999 to 9999.
- An offset is up to 25:59:59 in either direction.

A format that does not compile in that syntax MUST be rejected when the
configuration is built. How a format without a year, an offset or a time of
day is completed is defined in `../mapper.md`.

## Timestamps in a response

A timestamp is written as RFC 3339 text when its year in its own offset is
from 0 to 9999, its offset is less than 24 hours and has no seconds:

- `YYYY-MM-DDTHH:MM:SS`, then `.` and the fraction of a second without
  trailing zeros when it is not zero, then `Z` for an offset of zero or else
  `+HH:MM` or `-HH:MM`.
- Examples: `2026-11-18T09:30:00Z`, `2026-11-18T09:30:00.25+09:00`.

Otherwise it is written as a JSON object of `nanos`, `offset_seconds` and
`seconds`: the nanoseconds of the second, the offset in seconds east of UTC
and the seconds since 1970-01-01T00:00:00Z.

## Reference cases

`../reference-cases/mapper.tsv` holds RFC 3339 texts and what the reference
implementation reads from them, `../reference-cases/timestamp.tsv` formats,
texts and the times read with them, and `../reference-cases/spec.tsv` the
JSON text written for timestamps; they decide the cases this document leaves
open.

[time format description]: https://time-rs.github.io/book/api/format-description.html
