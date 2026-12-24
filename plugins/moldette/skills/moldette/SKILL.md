---
name: moldette
description: Write, check, debug and deploy moldette configurations, which turn raw records (JSON, CSV and other delimited text, logs read with a regular expression such as nginx or syslog lines, key=value pairs) into records of a declared output schema. Use this skill whenever the user wants to normalize or map records with moldette, writes or edits a moldette YAML or JSON configuration, asks why a field comes out as `emptied`, `missing_required` or `malformed`, sees an error from `moldette check`, or runs `moldette-sidecar` (several configurations, metrics, Kubernetes), even if they only paste sample records and describe the fields they want.
---

# moldette

moldette turns one raw record into one record of a declared output schema in
three steps: a **parser** reads the record into named text fields, a **mapper**
fills each output field from those fields, and **resp** checks the result and
gives it one status. A configuration file in YAML or JSON describes all three.
Rules are keys, and a value calculated from several fields takes an expression.
What a configuration cannot express is done by the caller, or by a Rust program
that registers its own formats and ops.

The `moldette` command checks a configuration and runs it over records;
`moldette-sidecar` serves the same over HTTP next to an application. Check
the installed version with `moldette --version`: this skill describes 0.23, and
notes which version a newer key or option needs.

## Working on a configuration

Build the configuration from real records, and let the tool tell you what is
wrong. Each step below is cheap, and skipping them is how configurations end up
emptying fields that looked fine on paper.

1. **Collect samples.** Ask for, or find, 3 to 10 raw records, including odd
   ones: missing fields, `-` or empty values, other timestamp forms, a line
   that is not a record. Ask which output fields are wanted and which of them
   every record must have.

2. **Pick the parser format** from the shape of one record:

   | Record | Format | Field path |
   |---|---|---|
   | one JSON object | `json` | JSON Pointer: `/customer/id`, `/items/0/sku` |
   | CSV or other delimited line | `delimited` with `delimiter` | column index as text: `"0"`, `"1"`; or the names in `columns` |
   | log line with a fixed layout (nginx, syslog) | `regex` with `pattern` | name of a capture group |
   | `key=value` pairs, logfmt | `kv` with `pair_delimiter`, `key_value_delimiter`; `value_end: next_key` when values without quotes contain the pair delimiter | the key |
   | text without a structure of its own, read by the ops of the mapper | `text` | `text`, the whole record |

   A field that holds text in another format, such as a JSON body after a
   delimited header, is parsed again with `bodies`.

3. **Write the configuration** in the order schema, parser, mapper, resp. Start
   small: a schema field with no mapper rule reads the parser field of the same
   name, so name parser fields after schema fields where you can and add rules
   only where a value needs a different source, a fallback, a default or ops.
   The keys are defined in `references/specification/` and shown with
   examples in `references/configuration.md`.

4. **Check it**: `moldette check config.yaml`. Errors carry the key path and,
   for YAML, the line and column; fix them one by one. Warnings (a parser field
   no rule reads, an optional field with no source) usually mean a typo or a
   leftover. `references/troubleshooting.md` lists the common messages.

5. **Run it on the samples**: `moldette run config.yaml samples.ndjson` prints
   one JSON response per record and a status count on standard error.
   `moldette explain` adds, for each field, what was read and what each op
   produced, which is the fastest way to see why a field is empty.

6. **Iterate** until every sample gives the expected status. An `emptied`
   field means a text was read but did not survive the ops or the type
   conversion; `emptied_by` names the op, or `type` for the conversion
   (from moldette 0.21). A field of `missing_required` is also in `emptied` when its
   text was rejected; otherwise nothing was read for it. `record` is the
   number of the record in the input. With `classifiers`, or when the
   configuration will be edited again, keep the samples with the values they
   must give as example records and run `moldette test config.yaml
   examples.yaml` (from moldette 0.20) on each change; the format is in
   `references/configuration.md`.

7. **Choose how it runs**: in a Rust program through the `moldette` crate,
   over files and pipes with the `moldette` command, or next to an application
   with `moldette-sidecar`. For the sidecar, read `references/sidecar.md`, and
   take option names, paths and defaults from it or from
   `moldette-sidecar --help` rather than from other tools' conventions: the
   processing endpoints are `/v1/process` and `/v1/process/<name>`, and the
   configurations are positional `<name>=<path>` arguments. From 0.8, a
   sidecar can also read named configurations from an `http` URL with
   `--config-source` and check one with `POST /v1/check`, for configurations
   that change while it runs.

Options take their value as the next argument (`--threads 4`). moldette 0.8
also accepts `--threads=4`; moldette 0.7 does not, so a manifest written with
the joined form fails to start on 0.7. Write the separate form when the
version is unknown.

## Rules that are easy to get wrong

- **Types convert strictly.** `int` refuses `1.0` and ` 1`; `bool` takes only
  `true` and `false`; `float` takes a decimal point only, so `12,5` is
  refused, and no built-in op rewrites text to fix that; `timestamp` takes RFC
  3339 only, so other forms need the `timestamp` op with a format. A text that
  does not convert leaves the field without a value.
- **`timestamp` formats** use the format description syntax of the Rust `time`
  crate (`[day]/[month repr:short]/[year]:[hour]:[minute]:[second]`), not
  strftime (`%d/%b/%Y`); a strftime pattern passes `moldette check` but matches
  nothing. A format without a time of day, such as `[year]-[month]-[day]`,
  reads the start of the day; moldette 0.7 gives no value for it, so there
  include a time in the format or keep the field a `string`.
- **A format without a year** needs `year`, or from moldette 0.9 a reference
  time: `--reference-time` for `moldette run`, the arrival time or the
  `moldette-reference-time` header in the sidecar. `year` wins when both are
  given, so a long-running sidecar leaves `year` out.
- **Rewriting part of a text**, such as the thousands separators of `1,250`,
  needs the `replace` op from moldette 0.11 (`pattern`, `with`); `with` takes
  `${1}` or `${name}`, never `$1`, and a pattern that can match the empty
  text, such as `,*`, is rejected.
- **One value from several fields**, such as a date and a time in two CSV
  columns, needs a rule `template` from moldette 0.11 (`"{date}T{time}"`);
  `{{` and `}}` are braces, and a missing field leaves the rule without text.
- **Mixed case**, such as `Example.COM` or `get`, needs `lowercase` or
  `uppercase` from moldette 0.11; both follow Unicode 16.0.0 (`ß` becomes
  `SS`) and apply no language-specific rule.
- **Local time with daylight saving time** needs `time_zone` (an IANA name
  such as `Europe/Berlin`) from moldette 0.11; `offset` is one fixed offset
  for the whole year, so it reads part of the year an hour off.
- **Several values in one field** need moldette 0.9: `list: true` on the
  schema field, and either a JSON path with `-` at the array
  (`/items/-/sku`) or a `split` without `index` in its rule. Ops after that
  `split` run on each item, an item that fails is left out and reported in
  `emptied` as `name[index]`, and a field name cannot contain `[` or `]`.
- **Input that is not UTF-8** needs moldette 0.11: `--encoding <label>` with a
  WHATWG label such as `euc-kr` or `shift_jis`, for `moldette run` and per
  configuration in the sidecar. Earlier versions stop at the first such record
  with `not valid UTF-8`; `--invalid-bytes replace` puts U+FFFD in place of
  bytes that do not decode instead.
- **`fallback` versus `coalesce`.** `fallback` is read when the source gives no
  value after its ops and conversion. `coalesce` picks the first source field
  present in the record and does not move on when that value fails to convert.
- **A value written in different ways** takes `candidates` in place of `from`,
  from moldette 0.21: a list of `{from, via}` or `{template, via}`, of which the
  first that gives a value after its ops and conversion fills the field. The
  `via` of the rule runs after that of each candidate.
- **A rule that depends on other fields takes `when`**, from moldette 0.18:
  `when: {field: type, equals: refund}`, with `in`, `matches` or `exists` in
  place of `equals`. From 0.19 also `gt`, `gte`, `lt` and `lte` with a number,
  `all` and `any` with a list of conditions, and `via` with ops for the text
  before the test, such as an `extract` that takes `93.5` from `cpu 93.5%`. A
  field may have several such rules, tried in order, and a rule without `when`
  goes last. There is no `not`: put a rule for the records to leave out first.
- **A value calculated from several fields takes `expr`** in place of `from`,
  from moldette 0.22, experimental: `expr: float(price) * int(quantity)`. A
  field is a text, so convert it with `int`, `float`, `bool`, `ip` or
  `timestamp` before arithmetic or an order comparison. `a ?? b` takes `b` when
  `a` has no value, `if(c, a, b)` chooses, and `concat(a, b)` joins texts. It
  is not combined with `via` or `fallback` and fills no list field. A `when`
  can also be such a text, as in `when: status == "paid" && float(total) > 100`.
  The operators, functions and limits are in
  `references/specification/expression.md`.
- **A text that decides several fields takes `classifiers`** in the mapper, from
  moldette 0.19, instead of one `classify` op per field. Each has a source
  (`from`, `coalesce` or `template`), `fields` with the names it gives, `rules`
  with `pattern`, `when` or both and a map `values`, and an optional map
  `default`. The first rule that applies gives its values, which the rules of
  the mapper read like parser fields. The names must differ from the parser
  fields, and a classifier cannot read another one.
- **`default` applies only when no source text is read.** An empty string is a
  text, so it is converted (and usually emptied) rather than replaced by the
  default; use `empty_as_none` or `none_values` for such values.
- **JSON values keep their JSON text.** A JSON number `40` reaches the mapper as
  the text `40`, and an array or object as its JSON text, which a `string`
  field keeps as is.
- **One record at a time.** Joins, aggregation and lookups against external
  data are the caller's.
- **A CSV header row** needs `header: true` and `columns: [a, b, c]` in a
  `delimited` parser, from moldette 0.15. Paths are then column names, and an
  input whose header differs from `columns` is refused. On an older version,
  remove the header row and use column indexes.
- **Look-around, backreferences, atomic groups and possessive repetitions**
  need `limits: {backtrack_steps: 1000000}` from moldette 0.16; without it such
  patterns are rejected. Prefer a pattern without them, as it needs no limit.
- **In YAML, quote what YAML would misread**: column indexes and lookup keys
  that look like numbers are text in moldette, and regular expressions are
  safest in single quotes.

## Example

A JSON order record mapped onto a schema, with one rule that reads a nested
field and falls back to another:

```yaml
schemas:
  - name: order
    version: 1
    fields:
      - {name: id, type: string, required: true}
      - {name: customer, type: string}
      - {name: total, type: float, required: true}
      - {name: created_at, type: timestamp, required: true}

parser:
  format: json
  fields:
    id: /id
    customer_id: /customer/id
    email: /customer/email
    total: /total
    created_at: /created_at

mapper:
  schema: {name: order, version: 1}
  rules:
    - {target: customer, from: customer_id, fallback: email}

resp:
  schema: {name: order, version: 1}
```

```text input
{"id":"A-1","customer":{"id":"C-100"},"total":25.5,"created_at":"2026-11-18T09:30:00Z"}
{"id":"A-2","customer":{"email":"b@example.com"},"total":"n/a","created_at":"2026-11-18T10:00:00Z"}
```

```json output
{"status":"ok","fields":{"id":"A-1","customer":"C-100","total":25.5,"created_at":"2026-11-18T09:30:00Z"},"emptied":[]}
{"status":"missing_required","fields":["total"],"emptied":["total"],"emptied_by":{"total":"type"},"record":2}
```

The second record's `total` is a text that is not a number, so the field has
no value, and because it is required the record is `missing_required`.

## References

The reference files are copies of the project's `docs/CONFIGURATION.md`,
`docs/TROUBLESHOOTING.md`, `docs/SIDECAR.md` and the documents of
`specification/`; where they mention those paths, read the copy here.

- `references/specification/`: every configuration key, the formats, the ops
  and their arguments, the field types and the response statuses.
- `references/configuration.md`: an example of each format and op.
- `references/troubleshooting.md`: response statuses, `moldette check`
  messages and how to fix them.
- `references/sidecar.md`: running `moldette-sidecar`, several configurations,
  configurations read from a URL, limits, metrics and Kubernetes.
