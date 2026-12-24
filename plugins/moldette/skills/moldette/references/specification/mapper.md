# Mapper

Status: Draft\
Version: 0.22\
Date: 2026-12-24

## Scope

This document defines the `mapper` section: how each field of one schema is
filled from the parser fields, by rules, ops and classifiers, including list
fields.

## Out of scope

The field types and the text each accepts, defined in `core.md`. The syntax of
regular expressions, defined in `syntax/regex.md`, and of `timestamp`
formats, defined in `syntax/timestamps.md`. Expressions, defined in
`expression.md`.

## Terminology

- **rule**: how one schema field is filled.
- **source text**: the text a rule reads, from `from`, `coalesce`,
  `constant`, `template` or an item of `candidates`.
- **candidate**: an item of `candidates`, one of the sources a rule tries in
  order.
- **op**: a step that changes the text of a rule before it converts to the
  field type.
- **condition**: the `when` of a rule, a test on a parser field or several
  conditions, that decides whether the rule applies to a record.
- **classifier**: an item of `classifiers`, which reads one text and gives the
  values of several fields.
- **reference time**: a time given with the records by the caller, such as
  when they were received.

## Section

| Key | Value | Required |
|---|---|---|
| `schema` | `{name, version}` of an entry of `schemas` | yes |
| `classifiers` | lists of rules that each give several fields at once (Classifiers) | no |
| `rules` | rules for some or all schema fields | no |
| `explicit_rules` | `true` to leave a schema field without a rule empty instead of reading the parser field of the same name | no, `false` |

A field without a rule reads the parser field of the same name, unless
`explicit_rules` is `true`.

A field has no value when no source text is read for it, or when it has
rules and none of them applies to the record (Conditions). When a source text is
read but the field still ends without a value, because an op cannot handle the
text or the text does not convert to the field type, the field is emptied
(`core.md`).

## Rules

Each rule fills one schema field. A field has more than one rule only with
conditions (Conditions).

| Key | Value | Required |
|---|---|---|
| `target` | the schema field | yes |
| `from` | the parser field to read | exactly one of `from` to `expr` |
| `coalesce` | parser fields; the first one present in the record is read | exactly one of `from` to `expr` |
| `constant` | a text taken without reading the record | exactly one of `from` to `expr` |
| `template` | a text in which `{name}` is the text of the parser field `name` | exactly one of `from` to `expr` |
| `candidates` | sources with their own ops, tried in order (Candidates) | exactly one of `from` to `expr` |
| `expr` | an expression that gives the value (Expressions) | exactly one of `from` to `expr` |
| `fallback` | the parser field read when the source gives no value, after ops and conversion | no |
| `default` | the text taken when no source text is read; it MUST convert to the field type | no |
| `via` | ops applied in order to the text before conversion | no |
| `when` | the condition under which the rule applies | no |

The ops run on the fallback text as well, but not on `default`.

In a `template`, `{{` and `}}` are one brace each, and any other text is
written as is (#209). A `{` without a closing `}`, an empty name and a `}`
that is not part of `}}` MUST be rejected. When a field the template names is
not in the record, no source text is read, as for a `from` whose field is not
in the record, so `fallback` and `default` apply. An empty text is a text, so
`{date}T{time}` with an empty `time` reads `2026-11-18T`.

### Candidates

`candidates` is a list of sources for the field, tried in the order they are
written (#331). Each item is a map with these keys:

| Key | Value | Required |
|---|---|---|
| `from` | the parser field to read | one of `from` and `template` |
| `template` | a text as for a rule (Rules) | one of `from` and `template` |
| `via` | ops applied in order to the text of this candidate | no |

The ops of the candidate run first and the ops of the rule after them, as if
they were one list. A candidate whose source text is not read, whose text an op
cannot handle, or whose text does not convert to the field type leaves the
field to the next candidate. The first candidate that gives a value fills the
field, and the ones after it are not read.

`default` applies when no candidate reads a source text. When one or more read
a text and none gives a value, the field is emptied. An empty `candidates`, and
`fallback` in the same rule, MUST be rejected.

For a list field, a candidate that gives a list fills the field, also when some
of its items are left out. The ops of the candidate and those of the rule have
at most one `split` without `index` together (Lists).

### Expressions

`expr` is a text with an expression (`expression.md`), which gives the value of
the field from one or more fields of the record (#341). It is experimental, as
that document says. The type of the expression MUST be the field type, with two
exceptions:

- a `string` is converted to the field type as a source text is
- an `int` is converted to the closest double for a `float` field

When the expression is absent, `default` applies, and without it the field has
no value. When the expression fails, or its text does not convert, the field is
emptied with the cause of the expression, or `type`.

The conversion comes after the whole expression. For a `float` field,
`price ?? amount` gives the text of `price` whenever the field is in the
record, also when it is not a number, while `float(price) ?? float(amount)`
goes on to `amount`. The configuration check warns about the first form
(`configuration.md`).

`expr` MUST be rejected with `via` or `fallback` in the same rule, and for a
list field. A field whose path has `-` (`parser.md`) is only read by `exists`.

```yaml
rules:
  - target: total
    expr: 'round(float(price) * float(quantity), 2) ?? float(amount)'
  - target: size
    expr: 'if(int(quantity) >= 100, "bulk", "retail")'
  - target: discount
    from: discount
    when: 'status == "paid" && float(total) > 100'
```

## Conditions

`when` is a condition, in one of three forms:

- a map with `field`, the parser field it tests, and exactly one test (#309)
- a map with `all` or `any` alone (#318)
- a text with an expression of the type `bool` (`expression.md`), which is
  experimental (#341). The condition holds when the expression gives `true`,
  and not when it gives `false`, is absent or fails.

| Key | Value | The condition holds when |
|---|---|---|
| `equals` | a text | the text of the field is this text |
| `in` | a list of one or more texts | the text of the field is one of them |
| `matches` | a regular expression | it matches anywhere in the text of the field |
| `exists` | `true` or `false` | with `true`, the field is in the record; with `false`, it is not |
| `gt` | a number | the text of the field is a number greater than this one |
| `gte` | a number | the text of the field is this number or a greater one |
| `lt` | a number | the text of the field is a number less than this one |
| `lte` | a number | the text of the field is this number or a lesser one |

| Key | Value | The condition holds when |
|---|---|---|
| `all` | a list of one or more conditions | each of them holds |
| `any` | a list of one or more conditions | one of them holds |

The conditions of `all` and `any` are written as `when` is, so they nest and
can be expressions. They are tested in order, and the tests end as soon as the
result is known.

A test other than `exists` MAY have the key `via`, a list of ops (Ops) applied
in order to the text of the field before the test. When an op gives no value,
the test does not hold. A `split` in it has an `index`.

A number is a text that converts to the type `float` (`syntax/values.md`), and
in a configuration a YAML plain scalar or a JSON number of that form. When both
sides convert to `int`, they are compared as integers, and otherwise as the
doubles they convert to. A text that is not a number, such as `93%`, passes
none of the four tests.

`equals` and `in` compare texts character for character, without trimming and
without regard to the field type. An empty text is a text, so `exists: true` holds for
it, and so does `equals: ""`. Every test but `exists` does not hold when
the field is not in the record. A parser field whose path has `-`
(`parser.md`) is in the record when its list is, also when the list is empty,
and has no text. A `matches` pattern that needs backtracking and takes more
steps than `backtrack_steps` allows (`configuration.md`) does not hold.

A rule without `when` applies to every record. The rules of a field are tried
in the order they are written, and the first rule that applies fills the
field: its source, `fallback`, `default` and ops decide the value as for a
field with one rule, and the rules after it are not tried, also when the rule
gives no value or the field is emptied. When no rule applies, the field has no
value and is not emptied, and the parser field of the same name is not read.

A rule without `when` is the last rule of its field: a rule for the same field
after it MUST be rejected. Rules of different fields may be written in any
order.

```yaml
rules:
  - {target: amount, from: refund_amount, when: {field: type, equals: refund}}
  - {target: amount, from: charge_amount, when: {field: type, in: [charge, capture]}}
  - {target: amount, constant: "0"}
  - {target: retry_after, from: retry_after, when: {field: status, matches: "^5"}}
  - target: priority
    constant: high
    when:
      all:
        - {field: type, equals: charge}
        - any:
            - {field: charge_amount, gt: 1000}
            - {field: note, via: [{extract: {pattern: 'load ([0-9.]+)%'}}], gte: 90}
```

## Classifiers

A classifier reads one text, finds the first of its rules that applies, and
gives the values of that rule as fields (#320). The rules of the mapper read
these fields by name as they read parser fields: in `from`, `coalesce`,
`template`, `expr`, `fallback` and `when`, and for a schema field of the same
name without a rule. Where the rest of this document says "in the record" of a
field a rule reads, a field a classifier gives counts as well.

| Key | Value | Required |
|---|---|---|
| `from` | the parser field to read | one of `from`, `coalesce` and `template` |
| `coalesce` | parser fields; the first one present in the record is read | one of `from`, `coalesce` and `template` |
| `template` | a text in which `{name}` is the text of the parser field `name` (Rules) | one of `from`, `coalesce` and `template` |
| `via` | ops applied in order to the text before the patterns are matched | no |
| `fields` | the names of the fields it gives, one or more | yes |
| `rules` | one or more rules, tried in the order they are written | yes |
| `default` | a map from a name in `fields` to a text, the values when no rule applies | no |

Each item of `rules` is a map:

| Key | Value | Required |
|---|---|---|
| `pattern` | a regular expression that matches anywhere in the text | one of `pattern` and `when`, or both |
| `when` | a condition (Conditions) | one of `pattern` and `when`, or both |
| `values` | a map from a name in `fields` to a text | yes |

A rule applies when its pattern matches and its condition holds, or the one of
the two that it has. The first rule that applies gives its `values`, and the
rules after it are not tried. When no rule applies, `default` gives the values.
A field that `values`, or `default` when no rule applies, leaves out is not in
the record.

The classifier has no text when its source is not in the record or an op gives
no value. A `pattern` does not match then, so only rules without a `pattern`
can apply, and `default` still gives the values when none does. A `split` in
`via` has an `index`.

A classifier reads the fields of the parser, also in its conditions, and not
those of another classifier. The names in `fields` MUST NOT be empty, repeat or
appear in another classifier. A configuration whose parser outputs a field of
the same name is rejected (`configuration.md`).

The patterns of one classifier share the steps of `backtrack_steps`
(`syntax/regex.md`). When they run out, the classifier gives no field, also
not those of `default`.

```yaml
classifiers:
  - from: message
    fields: [code, level]
    rules:
      - {pattern: 'disk.*full', values: {code: E-101, level: "3"}}
      - pattern: 'timed? ?out'
        when: {field: service, equals: payment}
        values: {code: E-201, level: "4"}
      - {when: {field: status, gte: 500}, values: {code: E-900}}
    default: {code: NONE}
```

## Ops

An item of `via` is the name of an op without arguments, such as `trim`, or a
map from one op name to its arguments.

| Op | Arguments | Result |
|---|---|---|
| `trim` | none | the text without leading and trailing characters of the Unicode property White_Space |
| `split` | `separator`: one character; `index`: a zero-based integer, left out for a list field | the part at `index` after splitting at `separator`; no value when there are fewer parts; without `index`, every part as an item of a list field |
| `extract` | `pattern`: a regular expression with exactly one capture group | the text of the group in the first match; no value without a match |
| `lowercase` | none | the text with each character replaced by its lowercase mapping |
| `uppercase` | none | the text with each character replaced by its uppercase mapping |
| `replace` | `pattern`: a regular expression that cannot match the empty text; `with`: a text | the text with each match of `pattern`, from the left and without overlap, replaced with `with`; the text itself without a match |
| `lookup` | `table`: a map from text to text; `default`: a text, or `keep_unmatched`: `true` | the value of the text in `table`, where the first entry wins when a key repeats; for a text not in the table, `default`, the text itself with `keep_unmatched`, or else no value |
| `timestamp` | `formats`: a list of formats; `year`: an integer; `offset`: `+HH:MM` or `-HH:MM`, or `time_zone`: the name of a time zone | the text read with the first format that matches it, written as RFC 3339; no value when none matches |
| `classify` | `rules`: a list of `{pattern, value}`, with `pattern` a regular expression; `default`: a text | the `value` of the first rule whose pattern matches anywhere in the text; for a text no pattern matches, `default`, or else no value |
| `empty_as_none` | none | no value for an empty text |

`default` and `keep_unmatched` of `lookup` MUST NOT be given together, nor
`offset` and `time_zone` of `timestamp`. A
`classify` rule may share its value with another rule, and its pattern needs
no capture group.

### lowercase and uppercase

A character is mapped with the full case mapping of the Unicode Character
Database 16.0.0 without conditions: its mapping in `SpecialCasing.txt` that
has no condition, or else its simple mapping in `UnicodeData.txt`, or else
the character itself. A mapping can have more than one character, as `ß` to
`SS` and `İ` to `i̇`. Language-specific mappings, such as those of Turkish
and Lithuanian, are not applied.

`lowercase` applies one condition, Final_Sigma: `Σ` becomes `ς` when the
nearest character before it that is not Case_Ignorable is Cased, and the
nearest character after it that is not Case_Ignorable is not Cased or there
is none. Cased and Case_Ignorable are the properties of Unicode 16.0.0, the
version of the regular expression tables (`syntax/regex.md`).
`../reference-cases/unicode/case.tsv` lists every mapping, the Final_Sigma
mapping and both properties. The case mappings of a language's standard
library MUST NOT be used instead, as they follow the Unicode version of the
library.

### replace

`with` is written as is, except that:

- `${n}`, with `n` a decimal number, is the text of capture group `n`, where
  `${0}` is the whole match, and `${name}` the text of the group named
  `name`. A group that takes no part in the match gives an empty text.
- `$$` is one `$`.

Any other `$`, a `${` without a closing `}`, and a number or name of a group
the pattern does not have MUST be rejected; `$1` without braces is one of
them. Which patterns can match the empty text is defined in
`syntax/regex.md`.

### timestamp

A format uses the format description syntax, version 2, of the Rust `time`
crate, such as `[day]/[month]/[year] [hour]:[minute]`.

- A format that reads no year takes `year` (up to 9999). Without `year`, it
  takes the year that puts the time closest to the reference time. Without
  either, it gives no value.
- The century and the last two digits of a year, `[year repr:century]` and
  `[year repr:last_two]`, are a year when a text gives both: `year` and the
  reference time are then not used. One without the other is not used, and
  the format reads no year. The calendar year and the year of an ISO week
  date, `base:iso_week`, are separate: the century of one does not complete
  the two digits of the other. The configuration check warns about a format
  in which a branch reads the last two digits without the century or the
  full year of the same calendar, also when the branch is inside an
  `[optional ...]` or a `[first ...]`. It decides on the structure of the
  format, without regard to whether a text can take the branch.
- A format that reads no offset takes `offset`, the offset of the local time in
  `time_zone`, or UTC without either. `time_zone` is defined in
  `syntax/timestamps.md`. Text of the format is compared with the record and
  not read, so `Z`, `UTC` or `GMT` in a format gives no offset.
- The configuration check of `configuration.md` reports a warning for a format
  in which a branch has `Z`, `UTC` or `GMT` as text and reads no offset, when
  the op has an `offset` other than `+00:00` and `-00:00` or a `time_zone`
  other than `UTC`, `Etc/UTC`, `GMT` and `Etc/GMT`. The word is a whole run of
  ASCII letters and digits, compared with case. An offset is read by
  `[offset_hour]` and by the parts of a Unix timestamp. Like the check of the
  year, it decides on the structure of the format.
- A format that reads no time of day reads the start of the day, such as
  `[year]-[month]-[day]` for `2026-11-18`.

## Lists

The rule of a list field reads one source text, like any rule, and a `split`
without `index` makes the items of the list from the parts of that text. The
ops before that `split` run on the whole text, and the ops after it run on
each item. A rule without such a `split` makes a list of one item. A rule has
at most one `split` without `index`, counted with the ops of each candidate, and only a list field takes one; a list
field takes no `default`.

Each item converts to the field type on its own. An item that an op cannot
handle or that does not convert is left out of the list and emptied as
`name[index]`, with its zero-based position among the parts. A text split into
more parts than `max_items` leaves the whole field without a value and empties
the field.

A list field that reads a JSON path with `-` (`parser.md`) takes the values
found there as its items, and every op of its rule runs on each item; such a
rule has no `split` without `index`.

## Errors

| Error | When |
|---|---|
| configuration rejected | a rule for a field not in the schema, a rule after a rule without `when` for the same field, a classifier without exactly one of `from`, `coalesce` and `template`, with an empty `fields` or `rules`, with a name in `fields` that is empty or that it or another classifier has already, with a name in `values` or `default` that is not in `fields`, with a rule without `pattern` and `when`, with an invalid `pattern` or with a `split` without `index`, a condition that is a map without exactly one of `field`, `all` and `any`, a `field` with none or more than one test, a test or `via` next to `all` or `any`, `via` with `exists`, an empty `in`, `all` or `any`, a `split` without `index` in a condition, an invalid `matches` pattern, an expression that `expression.md` rejects or whose type the field or the condition does not take, `expr` with `via` or `fallback` or for a list field, none or more than one of `from`, `coalesce`, `constant`, `template`, `candidates` and `expr`, an empty `candidates`, a candidate without exactly one of `from` and `template`, `candidates` with `fallback`, a `template` with a `{` not closed, an empty name or a lone `}`, a `default` that does not convert, an invalid op argument, `default` with `keep_unmatched`, `offset` with `time_zone`, a `time_zone` not in the time zone database, a `replace` pattern that can match the empty text, a `with` that refers to a group the pattern does not have or has another `$`, a `split` without `index` outside a list field or more than one in a rule, a `default` on a list field |
| emptied | a source text was read and the field or an item ends without a value, or the expression of the field fails; the cause is reported with it (`core.md`) |
