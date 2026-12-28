# Configuration

Status: Draft\
Version: 0.24\
Date: 2026-12-28

## Scope

This document defines the configuration file: its formats, how it is read and
checked, the errors of reading it, and the checks between its sections. The
keys of each section are defined in `core.md` (`schemas`), `parser.md`,
`mapper.md` and `resp.md`.

## Out of scope

How a program, a command or a sidecar finds a configuration file and chooses
between YAML and JSON. The text and the line and column of an error.

## Terminology

- **section**: one of the top-level keys `schemas`, `parser`, `mapper` and
  `resp`.
- **key path**: the location of a value, such as
  `mapper.rules[2].via[0].split.index`.
- **finding**: a result of the checks between sections, an error or a warning.

## File format

A configuration is written in YAML 1.2 or in JSON. A byte order mark at the
start of the file is skipped.

In YAML, a key that takes text accepts any scalar as written, so `index: 0`
and `constant: 10` need no quotes. In JSON, text is a JSON string, an integer
is a JSON number without sign or fraction, and a flag is `true` or `false`.

The top-level keys are:

| Key | Value |
|---|---|
| `schemas` | the output schemas, defined in `core.md` |
| `parser` | how a raw record is read into named fields, defined in `parser.md` |
| `mapper` | how each field of one schema is filled from those fields, defined in `mapper.md` |
| `resp` | how the mapped record is checked against one schema, defined in `resp.md` |
| `limits` | the limits of the regular expressions, defined in `syntax/regex.md` |

Each key is optional. Processing a record needs the first four.

## Reading a configuration

The file is checked when it is read. An implementation MUST reject the
configuration, with the key path of the value, when:

- the text is not valid YAML or JSON
- a YAML file has more than one document, an anchor, an alias or a tag
- maps and sequences are nested more than 128 deep
- a key is not a scalar, or a key appears more than once in one map
- a key is unknown, or a required key is missing
- none of the keys of a group that needs one of them is present, or two keys
  that exclude each other are both present
- a value has another kind than the key expects, or an integer is out of the
  range of its key, such as a `version` above 4294967295
- a field type, a parser format or an op does not exist
- `mapper.schema` or `resp.schema` names no entry of `schemas`, or two entries
  of `schemas` have the same name and version
- a section's own rules reject a value, such as a pattern that does not
  compile

## Checks between sections

After each section is built, the sections are checked against each other. An
error fails the build and a warning does not.

| Finding | Severity |
|---|---|
| a `from`, also of an item of `candidates`, a `coalesce`, `template`, `fallback`, a `field` in a `when` or an expression names a field that neither the parser outputs nor a classifier gives | error |
| a classifier reads or tests a field the parser does not output | error |
| a classifier gives a field that the parser outputs as well | error |
| a required field has no rule and no field of a parser or a classifier with the same name | error |
| `resp.schema` differs from `mapper.schema` | error |
| an optional field has no rule and no field of a parser or a classifier with the same name | warning |
| no rule or classifier reads a parser field, or no rule reads a field of a classifier | warning |
| a deprecated field is mapped | warning |
| a field that is not a list reads a parser field whose path has `-` | error |
| a rule splits with a `split` without `index` a parser field whose path has `-` | error |
| a `template` names a parser field whose path has `-` | error |
| a `when` tests a parser field whose path has `-` with another test than `exists`, or an expression reads it outside `exists` | error |
| a classifier reads the text of a parser field whose path has `-`, or tests it with another test than `exists` | error |
| `exists`, in an expression or in a `when`, names a field of a `delimited` format that has neither `empty_as_none: true` nor `none_values` | warning |
| a branch of a `timestamp` format reads the last two digits of a year without the century or the full year of the same calendar | warning |
| a branch of a `timestamp` format has the word `Z`, `UTC` or `GMT` as text and reads no offset, and the op or the function has an `offset` or a `time_zone` other than UTC | warning |
| a rule of a `classify` op or a classifier has the same `pattern` as an earlier rule, or neither has one, and the earlier rule has no `when` or the same one | warning |
| a rule of a `classify` op or a classifier has no `when` and a `pattern` that matches every text, and a later rule has a `pattern` | warning |
| the `expr` of a field of another type than `string` has the type `string` and is a chain of `??` with a field before the last `??` | warning |

The last five findings concern the mapper section alone.

A finding about a `timestamp` format is reported for each such format, with
the key path of the format and without a line and column. For a format in an
expression, the key path is that of the `expr` or the `when`. `mapper.md`
defines which formats it names.

The findings about rules are reported for each `classify` op and each
classifier on its own (#324). A repeated rule is reported with the key path of
the rule and names the first such earlier rule. Patterns are compared as
written, and two conditions are the same when they have the same keys and
values, in lists in the same order, or are expressions of the same text. A
pattern that matches every text is reported once, with the key path of the
pattern, and the rules after it are not examined. `syntax/regex.md` defines which patterns match every text.

## Formats and ops beyond the built-in ones

An implementation MAY let a program add parser formats and ops. An added
format takes the other keys of its parser section as arguments, and an added
op takes the keys of its map in `via`. Keys the added format or op leaves
unread MUST be rejected, and the names of built-in formats and ops MUST NOT be
reused. A configuration that uses only built-in formats and ops gives the same
responses in every implementation.

## Errors

A configuration that fails reading, building or the checks between sections is
rejected. The kind of the error and its key path are the same in every
implementation; the message and the line and column are not.
