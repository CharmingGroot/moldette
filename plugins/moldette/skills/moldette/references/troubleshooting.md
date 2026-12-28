# Troubleshooting

This page explains the status of a response, how to find why a field has no
value, and what the messages of `moldette check` mean. The configuration keys
are defined in `specification/` and shown with examples in
`docs/CONFIGURATION.md`.

## Response statuses

Every record ends with one status:

| Status | Meaning | What to look at |
|---|---|---|
| `ok` | the record maps onto the schema | `emptied` lists the fields whose text was read but did not survive, and `emptied_by` why |
| `emptied` | strict mode is on and a field was emptied | the fields listed, and `emptied_by` |
| `missing_required` | the required fields in `fields` have no value | `emptied`: a field in both lists held text that was rejected, a field only in `fields` had no text |
| `malformed` | the parser could not read the record | `reason`, and the record itself; an empty line of a `json` input is an empty record, and a JSON array needs `--records json` |

A required field whose text is rejected has no value, so the record is
`missing_required` rather than `ok`, with the field in `emptied` too.

`emptied_by` tells an optional value that is not in the text from a text that
was rejected. An `extract` that finds no match gives `"coupon":"extract"`, and
a text that is not a number for a `float` field gives `"total":"type"`:

| Cause | Meaning |
|---|---|
| the name of an op | the op gave no value for the text |
| `type` | the text does not convert to the field type |
| `max_items` | a list has more items than its field allows |

The `moldette` command and the sidecar add `record` to every response but
`ok`: the number of the record in the input file or the request body, counted
from 1. With `--records lines` it is the line number.

`moldette run` exits with status 0 whatever the responses are. With
`--require-ok` it exits with status 3 when a response is not `ok`, so a script
can tell that an input does not fit.

## Why a field has no value

Run the record through `moldette explain`. For each field it shows the source
read, the text found, the output of each op and the converted value:

```text
{"name":"total","reads":[{"source":{"field":"total"},"steps":[],"text":"12,5","value":null}]}
{"name":"placed_at","reads":[{"source":{"field":"placed"},"steps":[{"op":"timestamp","output":null}],"text":"2026-11-18 09:30","value":null}]}
```

Read it from left to right:

- **No read at all**: the parser did not output the field for this record.
  Check the path in `parser.fields`, and whether the record has the field.
- **A text, then an op with `output` null**: that op could not handle the
  text. Above, the `timestamp` format `[day]/[month]/[year] [hour]:[minute]`
  does not match `2026-11-18 09:30`; add a format that does. A format that
  reads no time of day, such as `[year]-[month]-[day]`, reads the start of the
  day.
- **A text, ops that pass, then `value` null**: the text does not convert to
  the field type. Above, `12,5` is not a `float`. The conversions are strict:
  `int` refuses `1.0` and surrounding spaces, `bool` takes only `true` and
  `false`, `timestamp` takes RFC 3339 only.
- **A text that should count as no value**, such as `-` or an empty string:
  use `none_values` or `empty_as_none` on the parser, or the `empty_as_none`
  op, so that the field is absent instead of emptied.

For a list field, the read of the source text carries the ops before the
`split` without `index` and no `value`. One read per item follows, with its
zero-based `element`, the item text, the ops after the `split` and the item's
value. A list read from a JSON path with `-` has the item reads only. An item
listed in `emptied` as `name[index]` has the read whose `element` is that
index.

A `default` applies only when no text is read: a text that is read and then
rejected leaves the field emptied, not defaulted. A `fallback` is read whenever
the source gives no value, including when its text is rejected. With
`candidates`, each candidate tried has its own reads, in order, and the last one
is the one used.

## Why a record is malformed

| Format | Common reasons |
|---|---|
| `json` | the record is not one JSON object, such as a partial line or an array |
| `delimited` | a quoted column without a closing quote, or with text after it, such as `"5" wide` |
| `regex` | the pattern does not match the record; the pattern may match anywhere, so anchor it with `^` and `$` and check each group against a failing line |
| `kv` | a pair with an empty key, or a quoted value without a closing quote or with text after it |
| `text` | none; every record is read |
| bodies | the text at a body path is not in the body's format; the reason names the body path |

## Messages of `moldette check`

Errors stop the configuration from being built; warnings do not. Each message
names the file, the key path and, for YAML, the line and column:

```text
error: order.yaml: parser: unknown key `separator` at line 10, column 3
```

| Message | Cause | Fix |
|---|---|---|
| ``unknown key `separator` `` | a key the section does not have, often a typo or a key of another format | see the keys of that section; `delimited` takes `delimiter` |
| ``missing one of `from`, `coalesce`, `constant`, `template`, `candidates`, `expr` `` | a rule without a source | give exactly one of them |
| ``keys `default` and `keep_unmatched` cannot be used together`` | two keys that exclude each other | keep one |
| ``expected …`` | a value of the wrong kind, such as a list where text is expected | in JSON, text must be a string and an integer a number |
| ``unknown field type `number` `` | not one of `string`, `int`, `float`, `bool`, `timestamp`, `ip` | use one of them |
| ``schema `t` version 2 is not defined`` | `mapper.schema` or `resp.schema` names a schema that `schemas` does not declare | match the name and version |
| ``field `x` is not in the output schema`` | a rule targets a field the schema does not have | add the field or fix the target |
| ``the parser outputs no field `amt` `` | a rule, one of its `candidates`, a classifier or a `when` names a field that neither the parser nor a classifier gives | add it to `parser.fields` or to the `fields` of a classifier, or fix the name; a classifier itself reads parser fields only |
| ``the template of field `x` names parser field `y`, which gives a list`` | a `template` names a parser field whose JSON path has `-` | read one element, such as `/items/0/sku`, or map the list to a list field with `from` |
| ``required field `x` has no source in any record`` | a required field has no rule and no parser field of the same name | add a rule or a parser field |
| ``field `x` has a rule after a rule without `when` `` | a rule that can never apply, as the one before it takes every record | put the rule without `when` last |
| ``expression is not valid at character 7: …`` | an `expr`, or a `when` written as a text, with a mistake in its syntax or its types; the character is counted in the expression | the message names the operator or the function; a field is a text until `int`, `float` or another function converts it |
| ``the expression of field `x` reads the text of parser field `y`, which gives a list`` | an `expr` reads a parser field whose JSON path has `-` | test it with `exists`, or read one element |
| ``the condition of field `x` tests the text of parser field `y`, which gives a list`` | a `when` compares a parser field whose JSON path has `-` | test it with `exists`, or read one element |
| ``a classifier reads the text of parser field `x`, which gives a list`` | the source or a `when` of a classifier reads a parser field whose JSON path has `-` | read one element, such as `/items/0/sku`, or test the field with `exists` |
| ``the parser outputs a field `x` as well`` | a name in the `fields` of a classifier is also a parser field | rename one of them |
| ``missing one of `pattern`, `when` `` | a rule of a classifier without a test | give one or both; put the values for all other records in `default` |
| ``expected a number`` | `gt`, `gte`, `lt` or `lte` with a quoted number, a unit or another text | write the number alone, such as `gt: 90` |
| ``unknown op `x` `` / ``unknown format `x` `` | not a built-in op or format | the command and the sidecar provide only the built-in ones |
| ``no rule reads field `x` `` (warning) | a field of the parser or a classifier that nothing uses | remove it, or map it |
| ``field `x` has no source in any record`` (warning) | an optional field that can never be filled | add a source, or remove the field |
| ``deprecated field `x` is mapped`` (warning) | a field marked `deprecated` still gets a value | stop mapping it when readers no longer need it |
| ``format `x` can read the last two digits of a year without its century, which are not used as a year`` (warning) | a branch of a `timestamp` format has `[year repr:last_two]` without `[year repr:century]`; a text that takes it gets `year` or the reference time, or no value | read a four-digit year, or write the century with a `replace` before the op |
| ``format `x` has `Z`, `UTC` or `GMT` as text, which is read in the `time_zone` or `offset` of the op`` (warning) | the designator in a `timestamp` format is only compared, so a time in UTC is read as local time | read these texts in a rule of their own with `when` and without `time_zone` or `offset`, see [the configuration guide](CONFIGURATION.md) |
| ``a field before `??` in the expression of field `x` is taken also when its text does not convert …`` (warning) | `price ?? amount` for a field that is not a `string` takes the text of `price` whenever the field is in the record | convert each side, as in `float(price) ?? float(amount)` |
| `` `exists` holds for field `x` also when its column is empty … `` (warning) | an empty column of a `delimited` record is an empty text, which `exists` takes as a value | `empty_as_none: true` in the parser |
| `` `mapper.classifiers[0].rules[0]` always applies before this rule`` (warning) | a rule of a classifier or a `classify` op has the pattern of an earlier rule, which has no `when` or the same one | remove one of them, change its pattern, or put the rule with a `when` first |
| ``later rules with a pattern never apply, as every text matches `x*` `` (warning) | a pattern such as `.*`, or one that ends with a stray vertical bar, matches the empty text as well | fix the pattern, move the rule to the end, or use `default` |

Op arguments are checked too: a `replace` pattern must not match the empty
text and its `with` may refer only to groups the pattern has, as `${1}` or
`${name}`, a `timestamp` format must be valid, and a `default` must convert to
the field type.

A regular expression that is rejected names its kind after the pattern, such
as ``argument `extract.pattern` has pattern `a++`: a repetition of a
repetition needs a group``:

| Kind | Fix |
|---|---|
| syntax error | fix the pattern; the syntax is that of the Rust `regex` crate |
| look-around is not supported | match the surrounding text with a capture group, split the work into two ops, or allow it with `limits.backtrack_steps` |
| backreferences are not supported | capture both parts and compare them outside moldette, or allow them with `limits.backtrack_steps` |
| atomic groups are not supported | write the pattern without the group, and check it on sample records: `(?>a+)a` never matches in a backtracking engine, while `a+a` matches `aa`; or allow them with `limits.backtrack_steps` |
| a repetition of a repetition needs a group | `a++` from other engines means `a+` here; write `a+`, or `(a+)+` to repeat a repetition; with `limits.backtrack_steps`, `a++` is possessive as in other engines |
| exceeds a limit | use ASCII classes such as `(?-u:\w)`, or raise `limits.regex_size_mib`; the patterns of a `classify` op or a classifier share the limit, and the error names the first rule that takes them over it |
| needs exactly one capture group | `extract` gives the text of one group: put the text to extract in `(...)`, and write other groups as `(?:...)`, such as `(?:a\|b)=(\d+)` |

## A source that changed

When an optional field stops arriving, its records are still `ok`, and a
renamed field looks the same as an absent one. `moldette run
--report-unknown` lists the fields that the configuration neither reads nor
names in `parser.ignored`, with the number of records that have them and the
first of those records. See `docs/CONFIGURATION.md`.

`--report-fields` shows the same change from the output side. It lists every
field of the output schema with the number of `ok` records that have a value
for it, the last of them when some have none, and the number of `ok` records
whose text for the field was rejected. With both options, a source that
renamed `src` to `srcip` after record 600 ends with:

```text
field: source_ip in 600 of 1000 ok records, last in record 600
unknown field: srcip in 400 records, first in record 601
```

A `default` counts as a value. Records that are not `ok` are left out, as
their responses have no values.

A CSV file whose header does not match `columns` stops with
``record 1: header column 1 is `qty`, not `item_name` ``: the columns were
moved, renamed or removed. Change `columns`, and `fields` if a name changed,
to the new header. Columns are counted from `0`.

## The sidecar

| Symptom | Cause |
|---|---|
| 404 `no configuration is named` | the name in `/v1/process/<name>` is not one given at start |
| 404 `name the configuration` | named configurations are running and the request went to `/v1/process` |
| last line `{"error":{"message":"not valid UTF-8",...}}` | the body is in another encoding: give it with `--encoding`, or replace the sequences with `--invalid-bytes replace` |
| 413 | the declared body is larger than `--max-body-bytes` |
| 503 with `Retry-After` | `--max-requests` requests are in progress |
| last line `{"error":{"record":N,...}}` | the body could not be read to the end, a record is longer than `--max-record-bytes`, or the request took longer than `--timeout`; the responses before it are complete |
| the request stalls, then ends with the time limit | the client sends the whole body before reading the response, and the responses outgrew `--max-buffer-bytes`; read the response while sending |

See `docs/SIDECAR.md` for the options.
