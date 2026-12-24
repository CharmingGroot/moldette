# Core: schemas, values and responses

Status: Draft\
Version: 0.22\
Date: 2026-12-24

## Scope

This document defines the output schema, the field types and the text each
type accepts, list fields, and the form of a response. The other documents use
these terms.

## Out of scope

How a field gets its text is defined in `mapper.md`, and when each response
status is given in `resp.md`. How a response is written as JSON is defined in
`syntax/json.md`, and which text each type accepts in `syntax/values.md` and
`syntax/timestamps.md`.

## Terminology

- **schema**: a named, versioned list of output fields.
- **value**: what a field holds after mapping: a value of its type, or for a
  list field a list of such values. A field may have no value.
- **emptied**: a field, or an item of a list field, for which a source text
  was read but which ends without a value.
- **response**: the result for one record, with one status.

## Schemas

`schemas` is a list of output schemas. Each entry has these keys:

| Key | Value | Required |
|---|---|---|
| `name` | the schema name | yes |
| `version` | a non-negative integer | yes |
| `fields` | the fields, in output order | yes |

Two entries MUST NOT share both name and version. `mapper.schema` and
`resp.schema` refer to an entry by name and version.

Each field has these keys:

| Key | Value | Required |
|---|---|---|
| `name` | the field name, unique in the schema, without `[` or `]` | yes |
| `type` | one of the types below | yes |
| `required` | `true` when a record without the field is reported as `missing_required` | no, `false` |
| `deprecated` | `true` for a field kept for older readers; it is never reported as missing, and the configuration check warns when it is still mapped | no, `false` |
| `list` | `true` for a list of values of `type` | no, `false` |
| `max_items` | for a list, the number of items it holds at most | no, `1024` |

## Types

The mapper converts the text it reads to the field type. A text that does not
convert leaves the field without a value.

| Type | Accepted text |
|---|---|
| `string` | any text |
| `int` | a decimal 64-bit integer such as `-42`, without spaces or a fraction |
| `float` | a decimal number such as `12.5` or `1e3`; `NaN` and infinities are refused |
| `bool` | `true` or `false` |
| `timestamp` | RFC 3339, such as `2026-11-18T09:30:00Z`; the offset is kept |
| `ip` | an IPv4 or IPv6 address |

## Lists

A field with `list: true` holds a list of values of its type. Each item
converts to the field type on its own. An empty list is a value, so it meets
`required`. A list holds at most `max_items` items; how a rule makes the items
is defined in `mapper.md`.

## Responses

A response has one of these statuses:

| Status | Members |
|---|---|
| `ok` | `fields`: the fields that have a value, with their values, in schema order; `emptied`: the emptied fields; `emptied_by`: the cause of each |
| `missing_required` | `fields`: the missing fields in schema order; `emptied`: the emptied fields, required or not; `emptied_by`: the cause of each |
| `emptied` | `fields`: the emptied fields; `emptied_by`: the cause of each |
| `malformed` | `reason`: why the record could not be read |

An emptied field is named by its name. An emptied item of a list field is
named `name[index]`, with its zero-based position among the parts the rule
made.

`emptied_by` gives each emptied field and item the cause of its missing value
(#157):

| Cause | When |
|---|---|
| the name of an op, such as `extract` | the op gave no value for the text |
| `type` | the text does not convert to the field type, or to the type of a function of an expression |
| the name of a function or an operator of an expression, such as `round` or `/` | it gave no value (`expression.md`) |
| `max_items` | the list has more items than its field allows |

When a field has several sources, the cause is that of the last source whose
text was read. A response without emptied fields has no `emptied_by`.

A field in both lists of `missing_required` held a source text that ended
without a value; a field only in `fields` had no source text.

A program that splits an input into records (`framing.md`) and writes their
responses adds `record` to each response other than `ok`: the number of the
record in that input, counted from 1, as framing errors count it. A header
(`parser.md`) is counted too.

The `reason` of `malformed` describes the error for people, and
implementations MAY word it differently.
