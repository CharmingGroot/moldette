# Parser

Status: Draft\
Version: 0.25\
Date: 2026-12-28

## Scope

This document defines the `parser` section: how one raw record is read into
named text fields by the built-in formats `json`, `delimited`, `regex`, `kv`
and `text`, and by bodies.

## Out of scope

How the input is split into records, defined in `framing.md`. The syntax of
regular expressions, defined in `syntax/regex.md`, and the JSON records
read, defined in `syntax/json.md`.

## Terminology

- **parser field**: a named text read from the record.
- **path**: where a parser field is in the record, in the notation of the
  format.
- **body**: the text at one path of the record, read again by a parser of its
  own.

## Section

| Key | Value | Required |
|---|---|---|
| `format` | `json`, `delimited`, `regex`, `kv`, `text`, or a format added by a program | yes |
| format arguments | the keys of the format, listed below | per format |
| `fields` | a map from field name to its path in the record | no |
| `bodies` | fields whose text is parsed again, listed below | no |
| `empty_as_none` | `true` to leave empty texts without a value | no, `false` |
| `none_values` | texts read as no value, such as `-` | no |
| `ignored` | paths of fields that are known but not read; `json` and `kv` only | no |

A path that the format cannot read MUST be rejected when the configuration is
built. A field whose path is missing from a record, or holds a JSON `null`,
has no value. A record the format cannot read at all gives a `malformed`
response.

`ignored` does not change what is read or the response. It tells a report of
the fields that the configuration does not know, which a program MAY give,
to leave out the fields at its paths and everything below them. Its paths
follow the rules of the format for the paths of `fields`.

## json

One JSON object per record. A path is a JSON Pointer (RFC 6901) such as
`/customer/address/city` or `/items/0/sku`, and `""` is the whole record.
Strings are read without their quotes and escapes; numbers, `true`, `false`,
arrays and objects keep their JSON text. The format has no arguments of its own.

At an array, the token `-` reads every element, such as `/items/-/sku` for the
`sku` of each item, and the field holds a list for a list field (`mapper.md`).
An element without a value at the rest of the path, or with `null`, adds
nothing, and an empty array gives an empty list. Where the value is an object,
`-` is the key `-`. A path has at most one `-` of this kind, and a body path
has none.

## delimited

One line per record, split into columns. A path is a zero-based column index
such as `"0"`, or with `columns` one of its names.

| Key | Value | Required |
|---|---|---|
| `delimiter` | one character other than `"`, line feed and carriage return | yes |
| `columns` | the names of the columns, in their order | no |
| `header` | `true` when the first record of an input is a header | no, `false` |

A column starting with `"` is quoted: it may contain the delimiter, and `""`
inside it stands for one quote. Spaces (U+0020) and tabs (U+0009) before the
opening quote and after the closing one, other than the delimiter, are not
part of the value, so `1, "a,b" , 7` has the columns `1`, `a,b` and ` 7`. The
delimiter or the end of the record MUST follow, or else the record is
`malformed`. A column without quotes keeps its spaces and tabs.

The names of `columns` MUST be unique and not empty. With `columns`, a path
that is an index and not a name MUST be rejected.

With `header`, a program that splits an input into records MUST NOT process
the first one and MUST check it before it processes any other: the header,
split into columns as a record is, MUST have the names of `columns` at their
positions. Otherwise the input is an error at record 1 and gives no response.
Columns after the last name are accepted, and the program SHOULD report them.
Without `columns`, any header is accepted. The header counts as record 1
(`core.md`), so the record after it is record 2.

## regex

One record searched with a regular expression. A path is the name of a capture
group.

| Key | Value | Required |
|---|---|---|
| `pattern` | the regular expression | yes |

The pattern may match anywhere in the record, so `^` and `$` are needed to
match all of it. A record without a match is `malformed`, and a group that
takes no part in the match leaves its field without a value.

## kv

One record of key-value pairs, such as logfmt. A path is a key, and the first
pair with that key gives the value.

| Key | Value | Required |
|---|---|---|
| `pair_delimiter` | the character between pairs | yes |
| `key_value_delimiter` | the character between a key and its value | yes |
| `value_end` | `pair_delimiter` or `next_key`, where a value without quotes ends | no, `pair_delimiter` |

The two delimiters MUST differ, and neither can be `"`, line feed or carriage
return. Consecutive pair delimiters count as one, and a pair splits at the
first key-value delimiter. A value starting with `"` is quoted: it may contain
both delimiters and uses the backslash escapes of JSON strings. A key without
a key-value delimiter leaves its field without a value, and a pair with an
empty key makes the record `malformed`.

A blank is a space (U+0020) or a tab (U+0009) other than the two delimiters.
Blanks before and after a key are not part of the key, and a path that starts
or ends with a space or a tab MUST be rejected. Text between pair delimiters
that has only blanks is not a pair. Blanks before the opening quote and after
the closing quote of a value are not part of the value; a pair delimiter or
the end of the record MUST follow them, or else the record is `malformed`. A
value without quotes keeps its blanks. With `,` and `=` as the delimiters,
`id = "A-1" , qty = 2` has the keys `id` and `qty` with the values `A-1` and
` 2`.

A value without quotes ends at the first pair delimiter. With
`value_end: next_key` it ends before the pair delimiters that precede the next
key, or at the end of the record without the pair delimiters there; blanks
after those pair delimiters are not part of the value either. The next key is
the first text of one or more characters other than the two delimiters, not
only blanks, that follows a pair delimiter and is directly followed by a
key-value delimiter. The value may thus contain pair delimiters, and a word
without a key-value delimiter after it is part of the value. In
`id=A-1 buyer=North Sea Trading status=paid`, `buyer` is `North Sea Trading`.
Quoted values are read alike with both settings.

## text

One record of any text (#334). The only path is `text`, the whole record
without its trailing line break. No record is `malformed`, and the format has
no arguments of its own.

## Bodies

A body is the text at one path of the record, parsed by a parser of its own
and adding its fields to the record. Each entry of `bodies` has the key `path`,
in the notation of the enclosing format, and the keys of a parser section,
including `bodies` of its own. A body that its parser cannot read makes the
record `malformed`. Field names MUST be unique across the record and its
bodies.

`ignored` of a body holds paths in the text of that body. `empty_as_none` and
`none_values` of a section also apply to the text at its
body paths, while each body applies its own settings to its fields.

## Errors

| Error | When |
|---|---|
| configuration rejected | a path the format cannot read, an empty or repeated name in `columns`, `ignored` with another format than `json` and `kv`, a missing or invalid format argument, a pattern that does not compile, a repeated field name |
| `malformed` | the format cannot read the record, a `regex` record does not match, a `kv` pair has an empty key, or a body cannot be read |
