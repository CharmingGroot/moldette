# JSON

Status: Draft\
Version: 0.21\
Date: 2026-12-24

## Scope

This document defines the JSON records the `json` format reads and the JSON
text of a response.

## Out of scope

JSON configurations, defined in `../configuration.md`. JSON paths, defined in
`../parser.md`.

## Terminology

- **lone surrogate escape**: a `\u` escape of a UTF-16 surrogate, U+D800 to
  U+DFFF, that is not part of a high and low surrogate pair.

## JSON records

A record of the `json` format is one JSON object (RFC 8259). There is no limit
on the nesting of values or on the length of numbers and strings. A record
that is not a JSON object is `malformed`.

A lone surrogate escape in a key a path reads, or in a string a field reads,
makes the record `malformed`. In a key or a string no path reads, it is
allowed; an implementation MAY instead report the record as `malformed`, and
lists this in its README.

## Responses

A response is one JSON object without whitespace between tokens. Its members
are, in this order, `status`, the members of its status and `record` when it
is given (`../core.md`):

```json
{"status":"ok","fields":{"id":"A-1","total":25.5},"emptied":[]}
{"status":"missing_required","fields":["id","total"],"emptied":["total"],"emptied_by":{"total":"type"},"record":2}
{"status":"emptied","fields":["total"],"emptied_by":{"total":"extract"},"record":3}
{"status":"malformed","reason":"record does not match the pattern","record":4}
```

The `fields` of `ok` is an object of the fields with a value, in schema order.
The other lists are arrays of names. `emptied_by` follows the list of the
emptied fields, as an object with a member for each of its names in the same
order; it is left out when the list is empty. `record` is a number.

## Values in a response

| Type | JSON |
|---|---|
| `string` | a string |
| `int` | a number without a fraction or exponent |
| `float` | a number, written as `values.md` defines; a value that is not finite, which only an op added by a program can make, is the string `NaN`, `inf` or `-inf` |
| `bool` | `true` or `false` |
| `timestamp` | as `timestamps.md` defines |
| `ip` | a string, as `values.md` defines |
| a list | an array of its items |

A string escapes `"` as `\"`, `\` as `\\`, the control characters U+0008,
U+0009, U+000A, U+000C and U+000D as `\b`, `\t`, `\n`, `\f` and `\r`, and the
other characters below U+0020 as `\u00` followed by two lower-case hex digits.
Every other character, `/` and non-ASCII characters included, is written as it
is. An implementation whose strings can hold a lone surrogate writes it as a
`\u` escape with four lower-case hex digits.

## Reference cases

`../reference-cases/parser.tsv` holds records and what the reference
implementation reads from them, and `../reference-cases/spec.tsv` the JSON
text it writes for values; they decide the cases this document leaves open.
