# Configuration

A configuration file describes how moldette turns one raw record into one
record of an output schema: the schema itself, how the parser reads the raw
record, how the mapper fills each output field and how the result is checked.
This guide shows each part with an example. The keys and their behavior are
defined in the specification: [configuration](../specification/configuration.md) for the
file and the checks, [core](../specification/core.md) for schemas, types and responses,
and [parser](../specification/parser.md), [mapper](../specification/mapper.md) and
[resp](../specification/resp.md) for the sections.

The examples are run by the tests of `moldette-config`: each configuration is
built, and the responses shown after an input are the ones `moldette run`
prints for it.

## File format

A configuration is written in YAML or JSON. The command and the sidecar read a
file whose name ends in `.json` as JSON and any other file as YAML. A file
with an unknown key, a repeated key, a missing required key or a value of the
wrong kind fails with the key path of the value, such as
`mapper.rules[2].via[0].split.index`, and for YAML with its line and column.

The top-level keys are `schemas`, `parser`, `mapper` and `resp`. Each is
optional. A program can build only the sections it uses, while
`moldette run`, `moldette explain` and the sidecar need all four.

This configuration reads orders sent as JSON. Fields of the schema without a
rule in `mapper` read the parser field of the same name:

```yaml
schemas:
  - name: order
    version: 1
    fields:
      - {name: id, type: string, required: true}
      - {name: status, type: string}
      - {name: total, type: float, required: true}
      - {name: paid, type: bool}
      - {name: created_at, type: timestamp, required: true}

parser:
  format: json
  fields:
    id: /id
    status: /status
    total: /total
    paid: /paid
    created_at: /created_at

mapper:
  schema: {name: order, version: 1}

resp:
  schema: {name: order, version: 1}
```

```text input
{"id":"A-1","status":"paid","total":25.5,"paid":true,"created_at":"2026-11-18T09:30:00Z"}
{"id":"A-2","total":"n/a","created_at":"2026-11-18T10:00:00+09:00"}
{"id":"A-3","status":"open"}
not json
```

```json output
{"status":"ok","fields":{"id":"A-1","status":"paid","total":25.5,"paid":true,"created_at":"2026-11-18T09:30:00Z"},"emptied":[]}
{"status":"missing_required","fields":["total"],"emptied":["total"],"emptied_by":{"total":"type"},"record":2}
{"status":"missing_required","fields":["total","created_at"],"emptied":[],"record":3}
{"status":"malformed","reason":"invalid JSON: expected ident at line 1 column 2","record":4}
```

The same configuration in JSON starts as follows:

```json config
{
  "schemas": [
    {
      "name": "order",
      "version": 1,
      "fields": [
        {"name": "id", "type": "string", "required": true},
        {"name": "total", "type": "float", "required": true}
      ]
    }
  ],
  "parser": {"format": "json", "fields": {"id": "/id", "total": "/total"}},
  "mapper": {"schema": {"name": "order", "version": 1}},
  "resp": {"schema": {"name": "order", "version": 1}}
}
```

## schemas

A schema lists the output fields in order, each with a type such as `string`,
`int`, `float`, `bool`, `timestamp` or `ip`, and whether it is required. The
mapper converts the text it reads to the field type, and a text that does not
convert leaves the field without a value. The keys of a field and the text
each type accepts are in [core.md](../specification/core.md#schemas).

## parser

The parser reads one raw record into named text fields with one format:
`json`, `delimited`, `regex`, `kv` or `text`. `fields` maps each field name to
its path in the notation of the format. The keys of each format are in
[parser.md](../specification/parser.md).

### json

A path is a JSON Pointer such as `/customer/address/city`, and `-` at an array
reads every element, such as `/items/-/sku`. The configuration at the start of
this guide uses this format, and [Lists](#lists) shows `-`.

### delimited

A path is a zero-based column index such as `"0"`. A column starting with `"`
may contain the delimiter, and `""` inside it stands for one quote. Spaces and
tabs around the quotes are skipped, so `1, "a,b", 7` has three columns; a
column without quotes keeps them, and the op `trim` removes them.

A record is one line, so a quoted column cannot hold a line break. The line
that opens such a column is `malformed`, and the rest of the column is read
as the next record, which is `ok` when its columns fit the configuration. A
program whose files hold line breaks in quoted columns reads them with its
own CSV reader and gives the rows to the mapper and resp layers, as
[`examples/reader-rows`](https://github.com/CharmingGroot/moldette/tree/main/examples/reader-rows) does.

```yaml
schemas:
  - name: export
    version: 1
    fields:
      - {name: id, type: string, required: true}
      - {name: name, type: string}
      - {name: quantity, type: int}

parser:
  format: delimited
  delimiter: ","
  fields:
    id: "0"
    name: "1"
    quantity: "2"

mapper:
  schema: {name: export, version: 1}

resp:
  schema: {name: export, version: 1}
```

```text input
S-1,Desk lamp,3
S-2,"Chair, oak",12
S-3,"The ""Big"" box",
```

```json output
{"status":"ok","fields":{"id":"S-1","name":"Desk lamp","quantity":3},"emptied":[]}
{"status":"ok","fields":{"id":"S-2","name":"Chair, oak","quantity":12},"emptied":[]}
{"status":"ok","fields":{"id":"S-3","name":"The \"Big\" box"},"emptied":["quantity"],"emptied_by":{"quantity":"type"}}
```

The empty last column of the third record is not an integer, so `quantity` is
listed in `emptied`.

A CSV file with a header row needs two more keys. `columns` names the columns,
in their order, so that a path is a name instead of an index, and
`header: true` says that the first record is the header:

```yaml
schemas:
  - name: export
    version: 1
    fields:
      - {name: id, type: string, required: true}
      - {name: quantity, type: int}

parser:
  format: delimited
  delimiter: ","
  columns: [item_id, item_name, qty]
  header: true
  fields: {id: item_id, quantity: qty}

mapper:
  schema: {name: export, version: 1}

resp:
  schema: {name: export, version: 1}
```

```text input
item_id,item_name,qty
S-1,Desk lamp,3
S-2,"Chair, oak",many
```

```json output
{"status":"ok","fields":{"id":"S-1","quantity":3},"emptied":[]}
{"status":"ok","fields":{"id":"S-2"},"emptied":["quantity"],"emptied_by":{"quantity":"type"}}
```

The header gives no response. It is compared with `columns` before any record
is processed, so a file whose columns moved stops instead of filling the wrong
fields:

```text
error: export.csv: record 1: header column 1 is `qty`, not `item_name`
```

A column added after the named ones is accepted, and the `moldette` command
warns about it. Without `columns`, the header is skipped unchecked. The
sidecar expects the header at the start of every request body.

### regex

A path is the name of a capture group. The pattern may match anywhere in the
record, so `^` and `$` are needed to match all of it.

```yaml
schemas:
  - name: access
    version: 1
    fields:
      - {name: client, type: ip, required: true}
      - {name: user, type: string}
      - {name: method, type: string}
      - {name: path, type: string}
      - {name: status, type: int, required: true}
      - {name: bytes, type: int}

parser:
  format: regex
  pattern: '^(?P<client>\S+) - (?P<user>\S+) "(?P<method>\S+) (?P<path>\S+)[^"]*" (?P<status>\d+) (?P<bytes>\S+)$'
  fields:
    client: client
    user: user
    method: method
    path: path
    status: status
    bytes: bytes
  none_values: ["-"]

mapper:
  schema: {name: access, version: 1}

resp:
  schema: {name: access, version: 1}
```

```text input
10.0.0.1 - alice "GET /orders HTTP/1.1" 200 512
10.0.0.2 - - "POST /orders HTTP/1.1" 201 -
garbage
```

```json output
{"status":"ok","fields":{"client":"10.0.0.1","user":"alice","method":"GET","path":"/orders","status":200,"bytes":512},"emptied":[]}
{"status":"ok","fields":{"client":"10.0.0.2","method":"POST","path":"/orders","status":201},"emptied":[]}
{"status":"malformed","reason":"record does not match the pattern","record":3}
```

With `none_values: ["-"]`, the `-` of the second record leaves `user` and
`bytes` without a value instead of failing to convert.

### kv

Key-value pairs, such as logfmt. A path is a key, and a quoted value may
contain both delimiters. Spaces and tabs around a key and around the quotes of
a value are skipped, so `id=A-1, note="a, b"` has the keys `id` and `note`; a
value without quotes keeps them, and the op `trim` removes them.

```yaml
schemas:
  - name: event
    version: 1
    fields:
      - {name: level, type: string, required: true}
      - {name: message, type: string}
      - {name: duration_ms, type: int}

parser:
  format: kv
  pair_delimiter: " "
  key_value_delimiter: "="
  fields:
    level: level
    message: msg
    duration_ms: duration_ms

mapper:
  schema: {name: event, version: 1}

resp:
  schema: {name: event, version: 1}
```

```text input
level=info msg="order saved" duration_ms=12
level=warn msg="retry \"A-2\"" duration_ms=
```

```json output
{"status":"ok","fields":{"level":"info","message":"order saved","duration_ms":12},"emptied":[]}
{"status":"ok","fields":{"level":"warn","message":"retry \"A-2\""},"emptied":["duration_ms"],"emptied_by":{"duration_ms":"type"}}
```

A value without quotes ends at the first pair delimiter, so a value that
contains one loses the rest. `value_end: next_key` reads such a value up to
the next key, a word directly followed by the key-value delimiter:

```yaml
schemas:
  - name: order
    version: 1
    fields:
      - {name: id, type: string, required: true}
      - {name: buyer, type: string}
      - {name: status, type: string}

parser:
  format: kv
  pair_delimiter: " "
  key_value_delimiter: "="
  value_end: next_key
  fields: {id: id, buyer: buyer, status: status}

mapper:
  schema: {name: order, version: 1}

resp:
  schema: {name: order, version: 1}
```

```text input
id=A-1 buyer=North Sea Trading status=paid
id=A-2 buyer=Harbor status=on hold
```

```json output
{"status":"ok","fields":{"id":"A-1","buyer":"North Sea Trading","status":"paid"},"emptied":[]}
{"status":"ok","fields":{"id":"A-2","buyer":"Harbor","status":"on hold"},"emptied":[]}
```

A word of the value that is directly followed by the key-value delimiter still
starts a new pair, as in `note=see lot=3`. A word that belongs to no key, such
as a flag, becomes part of the value before it.

### text

The only path is `text`, the whole record without its line break. It is for
records without a structure of their own, whose parts the ops of the mapper
read. No record is `malformed`, so a record without the expected parts is
found by a required field:

```yaml
schemas:
  - name: order_event
    version: 1
    fields:
      - {name: id, type: string, required: true}
      - {name: quantity, type: int}

parser:
  format: text
  fields: {line: text}

mapper:
  schema: {name: order_event, version: 1}
  rules:
    - target: id
      from: line
      via: [{extract: {pattern: 'order (\S+)'}}]
    - target: quantity
      from: line
      via: [{extract: {pattern: 'quantity (\d+)'}}]

resp:
  schema: {name: order_event, version: 1}
```

```text input
order A-1 saved, quantity 3
quantity 2, saved as order A-2
cache cleared
```

```json output
{"status":"ok","fields":{"id":"A-1","quantity":3},"emptied":[]}
{"status":"ok","fields":{"id":"A-2","quantity":2},"emptied":[]}
{"status":"missing_required","fields":["id"],"emptied":["id","quantity"],"emptied_by":{"id":"extract","quantity":"extract"},"record":3}
```

### ignored

`moldette run --report-unknown` lists, after the run, the fields of the
records that the configuration does not name, which shows when a source starts
to send something new. `ignored` names the fields that are known but not
needed, so that they are left out of the list:

```yaml
schemas:
  - name: order
    version: 1
    fields:
      - {name: id, type: string, required: true}
      - {name: city, type: string}

parser:
  format: json
  fields: {id: /id, city: /customer/city}
  ignored: [/meta, /customer/tags]

mapper:
  schema: {name: order, version: 1}

resp:
  schema: {name: order, version: 1}
```

```text input
{"id":"A-1","customer":{"city":"Oslo","tags":["new"]},"meta":{"source":"web"}}
{"id":"A-2","customer":{"city":"Bergen","tier":"gold"},"coupon":"WELCOME"}
```

```json output
{"status":"ok","fields":{"id":"A-1","city":"Oslo"},"emptied":[]}
{"status":"ok","fields":{"id":"A-2","city":"Bergen"},"emptied":[]}
```

The responses are the same with and without the option. The list follows the
status counts on standard error:

```text
2 records: 2 ok, 0 malformed, 0 missing_required, 0 emptied
unknown field: /coupon in 1 record, first in record 2
unknown field: /customer/tier in 1 record, first in record 2
```

A path also covers everything below it. `ignored` is for `json` and `kv`,
whose fields have names. The option reads each record once more, so a run
with it takes longer.

### bodies

A body is the text at one path of the record, such as a JSON payload in a
column, read again by a parser of its own.

```yaml
schemas:
  - name: delivery
    version: 1
    fields:
      - {name: received_at, type: timestamp, required: true}
      - {name: topic, type: string, required: true}
      - {name: order_id, type: string, required: true}
      - {name: total, type: float}

parser:
  format: delimited
  delimiter: "|"
  fields:
    received_at: "0"
    topic: "1"
  bodies:
    - path: "2"
      format: json
      fields:
        order_id: /id
        total: /total

mapper:
  schema: {name: delivery, version: 1}

resp:
  schema: {name: delivery, version: 1}
```

```text input
2026-11-18T09:30:00Z|orders|{"id":"A-1","total":25.5}
2026-11-18T09:31:00Z|orders|not json
```

```json output
{"status":"ok","fields":{"received_at":"2026-11-18T09:30:00Z","topic":"orders","order_id":"A-1","total":25.5},"emptied":[]}
{"status":"malformed","reason":"body `2`: invalid JSON: expected ident at line 1 column 2","record":2}
```

## mapper

The mapper fills each field of one schema from the parser fields. A field
without a rule reads the parser field of the same name. A field whose source
text is read but which ends without a value is listed in `emptied`, and
`emptied_by` names the op that gave no value, or `type` when the text did not
convert to the field type. The keys, the rules and the ops are in
[mapper.md](../specification/mapper.md).

### Rules

A rule reads one parser field (`from`), the first present of several
(`coalesce`), a fixed text (`constant`) or several fields written into one
text (`template`, with `{name}` for a field and `{{`, `}}` for braces), with
an optional `fallback` field and `default` text. A `template` reads no text
when a field it names is missing, so `fallback` and `default` apply.
A rule can also have a condition, `when` ([Conditions](#conditions)), and
several sources with their own ops ([Candidates](#candidates)), or a value
calculated from several fields ([Expressions](#expressions)).

```yaml
schemas:
  - name: order
    version: 1
    fields:
      - {name: id, type: string, required: true}
      - {name: customer, type: string}
      - {name: channel, type: string}
      - {name: currency, type: string}
      - {name: reference, type: string}
      - {name: total, type: float, required: true}

parser:
  format: json
  fields:
    order_id: /id
    legacy_id: /orderId
    customer_id: /customer/id
    email: /customer/email
    currency: /currency
    total: /total

mapper:
  schema: {name: order, version: 1}
  rules:
    - {target: id, coalesce: [order_id, legacy_id]}
    - {target: customer, from: customer_id, fallback: email}
    - {target: channel, constant: web}
    - {target: currency, from: currency, default: EUR}
    - {target: reference, template: "{order_id}/{customer_id}"}

resp:
  schema: {name: order, version: 1}
```

```text input
{"id":"A-1","customer":{"id":"C-100"},"currency":"USD","total":25.5}
{"orderId":"A-2","customer":{"email":"b@example.com"},"total":40}
```

```json output
{"status":"ok","fields":{"id":"A-1","customer":"C-100","channel":"web","currency":"USD","reference":"A-1/C-100","total":25.5},"emptied":[]}
{"status":"ok","fields":{"id":"A-2","customer":"b@example.com","channel":"web","currency":"EUR","total":40.0},"emptied":[]}
```

`total` has no rule and reads the parser field `total`.

`coalesce` reads the first field that is present, and an empty text is
present. A record whose columns are always there, such as a delimited one,
needs `empty_as_none: true` in the parser for `coalesce` to pass over an
empty column.

```yaml
schemas:
  - name: entry
    version: 1
    fields:
      - {name: id, type: string, required: true}
      - {name: amount, type: float}

parser:
  format: delimited
  delimiter: ","
  empty_as_none: true
  fields:
    id: "0"
    debit: "1"
    credit: "2"

mapper:
  schema: {name: entry, version: 1}
  rules:
    - {target: amount, coalesce: [debit, credit]}

resp:
  schema: {name: entry, version: 1}
```

```text input
E-1,12.50,
E-2,,40.00
```

```json output
{"status":"ok","fields":{"id":"E-1","amount":12.5},"emptied":[]}
{"status":"ok","fields":{"id":"E-2","amount":40.0},"emptied":[]}
```

Without `empty_as_none`, the second record reads the empty `debit`, and
`amount` is listed in `emptied`.

### Candidates

`candidates` takes the place of `from`, `coalesce`, `constant` and `template`
when a value is written in different ways. Each candidate has a `from` or a
`template` and its own `via`. They are tried in order, and the first one that
gives a value fills the field. A candidate gives none when its field is
missing, when an op cannot handle the text or when the text does not convert to
the field type. The `via` of the rule runs after that of the candidate, so ops
that all of them need are written once.

```yaml
schemas:
  - name: order
    version: 1
    fields:
      - {name: id, type: string, required: true}
      - {name: ordered_at, type: timestamp}

parser:
  format: json
  fields: {id: /id, note: /note, received_at: /received_at}

mapper:
  schema: {name: order, version: 1}
  rules:
    - target: ordered_at
      candidates:
        - {from: note, via: [{extract: {pattern: 'at=(\S+)'}}]}
        - from: note
          via:
            - extract: {pattern: 'on (\S+)'}
            - timestamp: {formats: ["[day]/[month]/[year]"]}
        - {from: received_at}

resp:
  schema: {name: order, version: 1}
```

```text input
{"id":"A-1","note":"at=2026-10-01T10:15:32Z","received_at":"2026-10-05T00:00:00Z"}
{"id":"A-2","note":"at=unknown on 01/10/2026","received_at":"2026-10-05T00:00:00Z"}
{"id":"A-3","note":"by phone","received_at":"2026-10-05T00:00:00Z"}
{"id":"A-4","note":"by phone"}
```

```json output
{"status":"ok","fields":{"id":"A-1","ordered_at":"2026-10-01T10:15:32Z"},"emptied":[]}
{"status":"ok","fields":{"id":"A-2","ordered_at":"2026-10-01T00:00:00Z"},"emptied":[]}
{"status":"ok","fields":{"id":"A-3","ordered_at":"2026-10-05T00:00:00Z"},"emptied":[]}
{"status":"ok","fields":{"id":"A-4"},"emptied":["ordered_at"],"emptied_by":{"ordered_at":"extract"}}
```

`default` applies only when no candidate reads a text. `fallback` is not
allowed next to `candidates`: add it as the last candidate. `moldette explain`
shows the candidates that were tried, in order, as the `reads` of the field.

### Conditions

A rule with `when` applies only to the records whose parser field passes one
test: `equals` a text, `in` a list of texts, `matches` a regular expression
anywhere in the text, or `exists` (`true` when the field is in the record,
`false` when it is not). The text is compared as it is, without trimming, and
a field that is missing passes only `exists: false`.

A field can have several rules. They are tried in the order they are written
and the first one that applies fills the field, so a rule without `when` goes
last. When none applies, the field has no value and is not listed in
`emptied`.

```yaml
schemas:
  - name: payment
    version: 1
    fields:
      - {name: id, type: string, required: true}
      - {name: amount, type: float}
      - {name: retry_after, type: int}

parser:
  format: json
  fields:
    id: /id
    type: /type
    status: /status
    charge_amount: /charge/amount
    refund_amount: /refund/amount
    retry_after: /retry_after

mapper:
  schema: {name: payment, version: 1}
  rules:
    - {target: amount, from: refund_amount, when: {field: type, equals: refund}}
    - {target: amount, from: charge_amount, when: {field: type, in: [charge, capture]}}
    - {target: amount, constant: "0"}
    - {target: retry_after, from: retry_after, when: {field: status, matches: "^5"}}

resp:
  schema: {name: payment, version: 1}
```

```text input
{"id":"P-1","type":"refund","status":200,"refund":{"amount":5.5},"retry_after":30}
{"id":"P-2","type":"capture","status":503,"charge":{"amount":40},"retry_after":30}
{"id":"P-3","type":"void","status":200}
```

```json output
{"status":"ok","fields":{"id":"P-1","amount":5.5},"emptied":[]}
{"status":"ok","fields":{"id":"P-2","amount":40.0,"retry_after":30},"emptied":[]}
{"status":"ok","fields":{"id":"P-3","amount":0.0},"emptied":[]}
```

`amount` comes from a different parser field for each `type`, and from the
constant for any other record. `retry_after` is read only when `status` starts
with `5`, so the first record has none.

Numbers are compared with `gt`, `gte`, `lt` and `lte`, and `all` and `any`
combine conditions, also within each other. A log line often holds the number
in a text or with a unit, and such a text is not a number. `via` applies ops to
the text before the test, as it does in a rule:

```yaml
schemas:
  - name: usage
    version: 1
    fields:
      - {name: host, type: string, required: true}
      - {name: level, type: string}

parser:
  format: json
  fields: {host: /host, region: /region, disk: /disk, message: /message}

mapper:
  schema: {name: usage, version: 1}
  rules:
    - target: level
      constant: high
      when:
        all:
          - {field: region, in: [east, west]}
          - any:
              - {field: disk, gte: 90}
              - field: message
                via:
                  - extract: {pattern: 'cpu ([0-9.]+)%'}
                gt: 80
    - {target: level, constant: normal}

resp:
  schema: {name: usage, version: 1}
```

```text input
{"host":"web-01","region":"east","disk":95}
{"host":"web-02","region":"west","disk":40,"message":"cpu 93.5% for 5 minutes"}
{"host":"web-03","region":"north","disk":99}
{"host":"web-04","region":"east","message":"cpu idle"}
```

```json output
{"status":"ok","fields":{"host":"web-01","level":"high"},"emptied":[]}
{"status":"ok","fields":{"host":"web-02","level":"high"},"emptied":[]}
{"status":"ok","fields":{"host":"web-03","level":"normal"},"emptied":[]}
{"status":"ok","fields":{"host":"web-04","level":"normal"},"emptied":[]}
```

A range takes two conditions of an `all`, one with `gte` and one with `lt`. To
leave some records out, put a rule for them first. `moldette explain` shows
the tests made for each field, with the text after each op.

### Expressions

`expr` takes the place of `from` when a value is calculated from several
fields. A field is always a text, so a number is converted first, with `int`
or `float`. The expression and its types are checked when the configuration is
built. A `when` can be an expression as well, one that gives `true` or
`false`.

```yaml
schemas:
  - name: order
    version: 1
    fields:
      - {name: id, type: string, required: true}
      - {name: total, type: float}
      - {name: size, type: string}
      - {name: customer, type: string}
      - {name: review, type: bool}

parser:
  format: json
  fields:
    id: /id
    price: /price
    quantity: /quantity
    amount: /amount
    first name: /customer/first
    last name: /customer/last
    status: /status

mapper:
  schema: {name: order, version: 1}
  rules:
    - target: total
      expr: round(float(price) * int(quantity), 2) ?? float(amount)
    - target: size
      expr: if(int(quantity) >= 100, "bulk", "retail")
    - target: customer
      expr: concat(trim(`first name`), " ", trim(`last name`))
    - target: review
      constant: "true"
      when: status == "paid" && !(int(quantity) in [1, 2, 3])

resp:
  schema: {name: order, version: 1}
```

```text input
{"id":"A-1","price":"19.99","quantity":3,"customer":{"first":"Mina ","last":"Park"},"status":"paid"}
{"id":"A-2","amount":"40","customer":{"first":"Joon"},"status":"paid"}
{"id":"A-3","price":"1.25","quantity":120,"status":"paid"}
{"id":"A-4","price":"n/a","quantity":2}
```

```json output
{"status":"ok","fields":{"id":"A-1","total":59.97,"size":"retail","customer":"Mina Park"},"emptied":[]}
{"status":"ok","fields":{"id":"A-2","total":40.0},"emptied":[]}
{"status":"ok","fields":{"id":"A-3","total":150.0,"size":"bulk","review":true},"emptied":[]}
{"status":"ok","fields":{"id":"A-4","size":"retail"},"emptied":["total"],"emptied_by":{"total":"type"}}
```

The second order has no `price`, so `??` takes the `amount`, and `size` and
`customer` have no value as a field they need is missing. In the last order
`price` is not a number: `total` is emptied, and `emptied_by` names the
function or the operator that failed, or `type` for a conversion.

The operators are `+ - * / %`, `== != < <= > >=`, `in [...]`, `&& || !` and
`??`, which takes the right side when the left one has no value. A field whose
name has other characters than letters, digits and `_` is written in
backticks.

`round(a)`, `floor(a)` and `ceil(a)` give an `int`, and `round(a, 2)` a
`float`. `/` always gives a `float`, so whole boxes of 12 are
`ceil(int(quantity) / 12)`. `seconds_between(from, to)` gives the time between
two timestamps, so the hours from an order to its delivery are
`round(seconds_between(timestamp(ordered_at), timestamp(delivered_at)) / 3600, 1)`.
`min(a, b, ...)` and `max(a, b, ...)` give the least and the greatest of two or
more numbers, so a discount of 10 %, at most 50, is
`min(float(total) * 0.1, 50)`. `abs(a)` gives a number without its sign, and
`pow(base, exponent)` a power as a `float`: `pow(0.5, weeks)` is halved for
each week.
The functions and the rules for missing values are in
[expression.md](../specification/expression.md).

In YAML, put an expression in single quotes when it starts with a quote, a
backtick, `!`, `-` or `[`, or contains `: ` or ` #`, or write it as a block
after `>-`.

- An expression reads a text as it is. `price ?? amount` takes the text of
  `price` whenever the field is in the record, also when it is not a number,
  and `moldette check` warns about it. `float(price) ?? float(amount)` moves on
  to `amount`.
- `via` and `fallback` are not allowed next to `expr`. Use the functions of the
  same names as the ops, such as `trim(a)`, and `??`.
- A list field takes no expression, and an expression reads a parser field that
  gives a list only in `exists(skus)`.
- `lookup` and `classify` have no function. Keep the op in a rule, or fill a
  field with a [classifier](#classifiers) and read it in the expression.

`moldette explain` shows the fields that the expression read and the value of
each function.

#### Missing and empty values

Three expressions give another result than they seem to when a value is missing
or empty. This configuration has each of them next to its alternative.

```yaml
schemas:
  - name: order
    version: 1
    fields:
      - {name: id, type: string, required: true}
      - {name: delivered, type: bool}
      - {name: price_or_zero, type: float}
      - {name: price, type: float}
      - {name: unpaid, type: bool}
      - {name: known_unpaid, type: bool}

parser:
  format: delimited
  delimiter: ","
  columns: [id, price, status, delivered_at]
  fields: {id: id, listed: price, status: status, delivered_at: delivered_at}
  empty_as_none: true

mapper:
  schema: {name: order, version: 1}
  rules:
    - {target: delivered, expr: exists(delivered_at)}
    - {target: price_or_zero, expr: float(listed) ?? 0.0}
    - {target: price, expr: 'if(exists(listed), float(listed), 0.0)'}
    - {target: unpaid, expr: '(status ?? "") != "paid"'}
    - {target: known_unpaid, expr: status != "paid"}

resp:
  schema: {name: order, version: 1}
```

```text input
A-1,19.99,paid,2026-12-01
A-2,,,
A-3,n/a,sent,
```

```json output
{"status":"ok","fields":{"id":"A-1","delivered":true,"price_or_zero":19.99,"price":19.99,"unpaid":false,"known_unpaid":false},"emptied":[]}
{"status":"ok","fields":{"id":"A-2","delivered":false,"price_or_zero":0.0,"price":0.0,"unpaid":true},"emptied":[]}
{"status":"ok","fields":{"id":"A-3","delivered":false,"price_or_zero":0.0,"unpaid":true,"known_unpaid":true},"emptied":["price"],"emptied_by":{"price":"type"}}
```

- An empty column is a text, so without `empty_as_none: true` in the parser
  `exists(delivered_at)` is `true` for all three records. `moldette check` warns
  about it.
- `float(listed) ?? 0.0` also gives `0.0` for `n/a`, and the response does not
  show it. `if(exists(listed), float(listed), 0.0)` replaces a missing price only,
  and a price that is not a number is in `emptied`.
- `status != "paid"` has no value for the second record, which has no `status`.
  `(status ?? "") != "paid"` gives `true`.

### Classifiers

A message often decides several fields at once, such as a code, a category and
a level. An item of `classifiers` reads one text, finds its first rule that
applies and gives the values of that rule as fields. The rules under `rules`
then read them like parser fields, and a schema field of the same name needs
no rule.

```yaml
schemas:
  - name: event
    version: 1
    fields:
      - {name: host, type: string, required: true}
      - {name: error_code, type: string, required: true}
      - {name: category, type: string}
      - {name: level, type: int}
      - {name: summary, type: string}

parser:
  format: json
  fields: {host: /host, service: /service, status: /status, message: /message}

mapper:
  schema: {name: event, version: 1}
  classifiers:
    - from: message
      fields: [code, category, level]
      rules:
        - pattern: 'disk.*full'
          values: {code: E-101, category: storage, level: 3}
        - pattern: 'timed? ?out'
          when: {field: service, equals: payment}
          values: {code: E-201, category: payment, level: 4}
        - when: {field: status, gte: 500}
          values: {code: E-900, category: server}
      default: {code: NONE}
  rules:
    - {target: error_code, from: code}
    - target: summary
      template: "{code} on {host}"
      when: {field: level, gte: 4}

resp:
  schema: {name: event, version: 1}
```

```text input
{"host":"web-01","service":"files","message":"disk 2 is full"}
{"host":"web-02","service":"payment","status":504,"message":"request timed out"}
{"host":"web-03","service":"mail","status":504,"message":"request timed out"}
{"host":"web-04","service":"mail","status":200,"message":"sent"}
```

```json output
{"status":"ok","fields":{"host":"web-01","error_code":"E-101","category":"storage","level":3},"emptied":[]}
{"status":"ok","fields":{"host":"web-02","error_code":"E-201","category":"payment","level":4,"summary":"E-201 on web-02"},"emptied":[]}
{"status":"ok","fields":{"host":"web-03","error_code":"E-900","category":"server"},"emptied":[]}
{"status":"ok","fields":{"host":"web-04","error_code":"NONE"},"emptied":[]}
```

A rule has a `pattern`, a `when` or both, and applies when all it has hold. The
third record matches the second pattern but comes from another service, so the
next rule is tried. A field that a rule leaves out, such as `level` in the
third rule, is absent, and the `fallback` or `default` of a rule that reads it
applies.

- `fields` names every field the rules may give, so a misspelled name in one of
  many rules is an error. A name the parser outputs as well is also an error.
- The text comes from `from`, `coalesce` or `template`, and `via` applies ops to
  it, as in a rule. In a record without the text, only rules without a
  `pattern` can apply, and `default` is given when none does.
- A classifier reads parser fields only, not those of another classifier.
- `moldette explain` shows which rule applied, counted from zero, and the
  values it gave. To have the rule in the output, give each rule a code as one
  of its values.

The patterns are searched together, so the time grows much more slowly than the
number of rules. Use the op `classify` when the text decides a single field.

The first rule that applies is used, so an earlier rule can hide a later one.
`moldette check` warns, with the line, about a rule with the pattern of an
earlier rule that has no `when` or the same one, and about a pattern that
matches every text, such as `.*` or `disk|`, when rules with a pattern follow
it. This holds for the op `classify` as well. To find a rule that applies to
the wrong records, see [Example records](#example-records).

### Ops

`via` applies ops in order to the text before it converts: `trim`, `split`,
`extract`, `replace`, `lowercase`, `uppercase`, `lookup`, `timestamp`,
`classify` and `empty_as_none`.

`lowercase` and `uppercase` use the case mappings of Unicode 16.0.0 in every
implementation, so `straße` becomes `STRASSE` and a final `Σ` becomes `ς`.
Language-specific rules, such as the dotless `ı` of Turkish, are not applied.

`replace` rewrites each match of `pattern` with `with`, such as the thousands
separators of `1,250`. In `with`, `${1}` or `${name}` is the text of a capture
group and `$$` is `$`; `$1` without braces is rejected. A pattern that can
match the empty text, such as `,*`, is rejected as well, because where it
matches differs between regex engines.

A `timestamp` format that reads no year takes `year`, or the year that puts
the time closest to the reference time of the records, such as when they were
received: `--reference-time` of the `moldette` command, the arrival time or
the `moldette-reference-time` header in the sidecar, or `Context` in the
library. A long-running process therefore leaves `year` out.

The last two digits of a year, `[year repr:last_two]`, are a year only next
to `[year repr:century]`: `[year repr:century][year repr:last_two]` reads
`2026` as a year, and `year` is then not used. Without the century the two
digits are not used: the text takes `year` or the reference time like one
whose format reads no year, and gives no value without either.
`moldette check` warns about a format with a branch that reads the two digits
alone, also inside an `[optional ...]` or a `[first ...]`. The warning does
not tell whether a text takes that branch. When every year of the input is in
one century, a `replace` before the op can write it, such as `(\d\d)$`
replaced with `20${1}` for a format that then reads `[year]`.

A format that reads no offset takes `offset`, a fixed offset for input from a
place without daylight saving time, or `time_zone`, an IANA time zone name
such as `Europe/Berlin`, for local time that changes its offset during the
year. A local time that occurs twice when the clocks go back is read with the
earlier offset, and one that is skipped when they go forward moves forward by
the length of the gap. The `moldette` command and the sidecar bundle the time
zone database; in the library, `time_zone` needs the `time-zone` feature of
the `moldette` crate.

`Z`, `UTC` and `GMT` in a format are text to match, not an offset. With an
`offset` or a `time_zone`, `[hour]:[minute]Z` reads `09:30Z` as 09:30 of that
local time, and `moldette check` warns about such a format. When one field has
both kinds of time, write two rules with `when`, the first for the texts with
the designator and without `time_zone`:

```yaml
schemas:
  - name: order
    version: 1
    fields:
      - {name: placed_at, type: timestamp}
parser:
  format: json
  fields: {placed: /placed}
mapper:
  schema: {name: order, version: 1}
  rules:
    - target: placed_at
      when: {field: placed, matches: 'Z$'}
      from: placed
      via:
        - timestamp: {formats: ["[year]-[month]-[day]T[hour]:[minute]Z"]}
    - target: placed_at
      from: placed
      via:
        - timestamp:
            formats: ["[year]-[month]-[day]T[hour]:[minute]"]
            time_zone: Europe/Berlin
resp:
  schema: {name: order, version: 1}
```

```yaml
schemas:
  - name: order
    version: 1
    fields:
      - {name: id, type: string, required: true}
      - {name: region, type: string}
      - {name: number, type: int}
      - {name: status, type: string}
      - {name: total, type: int}
      - {name: placed_at, type: timestamp}
      - {name: note, type: string}
      - {name: wrapped, type: bool}

parser:
  format: kv
  pair_delimiter: " "
  key_value_delimiter: "="
  fields:
    id: id
    status: status
    total: total
    placed: placed
    note: note

mapper:
  schema: {name: order, version: 1}
  rules:
    - {target: id, from: id, via: [trim]}
    - target: region
      from: id
      via:
        - split: {separator: "-", index: 0}
        - lowercase
    - target: number
      from: id
      via:
        - extract: {pattern: '-(\d+)$'}
    - target: status
      from: status
      via:
        - lookup:
            table: {P: paid, H: on hold}
            default: unknown
    - target: total
      from: total
      via:
        - replace: {pattern: ",", with: ""}
    - target: placed_at
      from: placed
      via:
        - timestamp:
            formats: ["[day]/[month]/[year] [hour]:[minute]"]
            time_zone: Europe/Berlin
    - {target: note, from: note, via: [trim, empty_as_none]}
    - target: wrapped
      from: note
      via:
        - classify:
            rules:
              - {pattern: '(?i)gift|present', value: "true"}
            default: "false"

resp:
  schema: {name: order, version: 1}
```

```text input
id=EU-1001 status=P total="1,250" placed="18/11/2026 09:30" note="  gift  "
id=US-1002 status=X total=80 placed=yesterday note="   "
```

```json output
{"status":"ok","fields":{"id":"EU-1001","region":"eu","number":1001,"status":"paid","total":1250,"placed_at":"2026-11-18T09:30:00+01:00","note":"gift","wrapped":true},"emptied":[]}
{"status":"ok","fields":{"id":"US-1002","region":"us","number":1002,"status":"unknown","total":80,"wrapped":false},"emptied":["placed_at","note"],"emptied_by":{"placed_at":"timestamp","note":"empty_as_none"}}
```

### Lists

A field with `list: true` holds a list of values. A `split` without `index`
makes the items from one text, and the ops after it run on each item. An item
that does not convert is left out and listed in `emptied` as `name[index]`.

```yaml
schemas:
  - name: host
    version: 1
    fields:
      - {name: name, type: string, required: true}
      - {name: addresses, type: ip, list: true}
      - {name: ports, type: int, list: true, max_items: 3}

parser:
  format: delimited
  delimiter: ";"
  fields: {name: "0", addresses: "1", ports: "2"}

mapper:
  schema: {name: host, version: 1}
  rules:
    - target: addresses
      from: addresses
      via:
        - split: {separator: ","}
        - trim
    - target: ports
      from: ports
      via:
        - split: {separator: ","}

resp:
  schema: {name: host, version: 1}
```

```text input
web-1;10.0.0.1, ::1;80,443
web-2;10.0.0.2, 10.0.0.300;80,443,8080,9000
```

```json output
{"status":"ok","fields":{"name":"web-1","addresses":["10.0.0.1","::1"],"ports":[80,443]},"emptied":[]}
{"status":"ok","fields":{"name":"web-2","addresses":["10.0.0.2"]},"emptied":["addresses[1]","ports"],"emptied_by":{"addresses[1]":"type","ports":"max_items"}}
```

A list field that reads a JSON path with `-` takes the values found there as
its items.

```yaml
schemas:
  - name: order
    version: 1
    fields:
      - {name: id, type: string, required: true}
      - {name: skus, type: string, list: true}
      - {name: quantities, type: int, list: true}

parser:
  format: json
  fields:
    id: /id
    skus: /items/-/sku
    quantities: /items/-/qty

mapper:
  schema: {name: order, version: 1}
  rules:
    - {target: skus, from: skus, via: [trim]}

resp:
  schema: {name: order, version: 1}
```

```text input
{"id":"A-1","items":[{"sku":" B-7","qty":2},{"sku":"C-3","qty":"two"}]}
{"id":"A-2","items":[]}
```

```json output
{"status":"ok","fields":{"id":"A-1","skus":["B-7","C-3"],"quantities":[2]},"emptied":["quantities[1]"],"emptied_by":{"quantities[1]":"type"}}
{"status":"ok","fields":{"id":"A-2","skus":[],"quantities":[]},"emptied":[]}
```

## resp

`resp` checks the mapped record against the schema and gives it one status:
`ok`, `missing_required`, `emptied` in strict mode, or `malformed`. The keys
and the statuses are in [resp.md](../specification/resp.md). A response other
than `ok` names its record with `record`, counted from 1.

```yaml
schemas:
  - name: order
    version: 1
    fields:
      - {name: id, type: string, required: true}
      - {name: total, type: float}

parser:
  format: json
  fields:
    id: /id
    total: /total

mapper:
  schema: {name: order, version: 1}

resp:
  schema: {name: order, version: 1}
  strict: true
```

```text input
{"id":"A-1","total":25.5}
{"id":"A-2","total":"n/a"}
{"id":"A-3"}
```

```json output
{"status":"ok","fields":{"id":"A-1","total":25.5},"emptied":[]}
{"status":"emptied","fields":["total"],"emptied_by":{"total":"type"},"record":2}
{"status":"ok","fields":{"id":"A-3"},"emptied":[]}
```

## limits

`limits` raises or lowers the limits of the regular expressions:
`regex_size_mib` for the compiled size of each pattern, `regex_cache_mib` for
the matching cache of the `regex` format and `extract`, and
`classify_cache_mib` for the matching cache of each `classify`. The defaults
are 10, 2 and 32 MiB, and the keys are defined in
[syntax/regex.md](../specification/syntax/regex.md#limits). `backtrack_steps`
is described below.

```yaml
schemas:
  - name: event
    version: 1
    fields:
      - {name: message, type: string}
      - {name: kind, type: string}

parser:
  format: kv
  pair_delimiter: " "
  key_value_delimiter: "="
  fields: {message: msg}

mapper:
  schema: {name: event, version: 1}
  rules:
    - target: kind
      from: message
      via:
        - classify:
            rules:
              - {pattern: '(?i)timed? ?out', value: timeout}
              - {pattern: '(?-u:\w)+ refused', value: refused}
            default: other

resp:
  schema: {name: event, version: 1}

limits:
  regex_size_mib: 20
  classify_cache_mib: 64
```

```text input
msg="request timed out"
msg="connection refused"
msg="ok"
```

```json output
{"status":"ok","fields":{"message":"request timed out","kind":"timeout"},"emptied":[]}
{"status":"ok","fields":{"message":"connection refused","kind":"refused"},"emptied":[]}
{"status":"ok","fields":{"message":"ok","kind":"other"},"emptied":[]}
```

Unicode classes such as `\w` and `\d` make a pattern large. A pattern that
fails with a size error usually repeats one, such as `\w{500}`. The ASCII
classes `(?-u:\w)` and `(?-u:\d)` are far smaller; otherwise `regex_size_mib`
can be raised.

The time a pattern takes grows with its compiled size and with the length of
the text. A program that takes patterns from its users can set a limit below
1 MiB with `regex_size_kib` in place of `regex_size_mib`, such as
`limits: {regex_size_kib: 256}`:

| Pattern | Compiled size |
|---|---|
| `total=([0-9.]+)` | 0.6 KiB |
| `id=(\S+)` | 2.2 KiB |
| `(\d{4}-\d{2}-\d{2})` | 40 KiB |
| `(\w+)` | 49 KiB |
| `(\w+)@\w+\.\w+` | 147 KiB |
| `((?:[ab]{1,1000}){1,5})c` | 547 KiB |
| `(\w{20})` | 976 KiB |

The last but one takes seconds on a text of 64,000 characters. The limit does
not bound the time by itself, so the length of the records has to be limited
as well. The sizes are those of the Rust implementation and can change with
its version.

A `classify` can have thousands of rules. It stays fast when each pattern
contains a fixed text that few other rules have, such as `a7` in
`disk.*a7.*failed`, as only the rules whose texts are in the record are tried.
Patterns without a fixed text of two characters or more, such as `\d+ .* \w+`,
are matched together: `regex_size_mib` applies to all of them, and many of them
can fill `classify_cache_mib` and match slowly. Each thread keeps its own
cache, so a process may use a cache limit once per pattern, or per `classify`,
and thread.

### backtrack_steps

Look-around, backreferences, atomic groups and possessive repetitions are
rejected by default, because the time they take can grow much faster than the
record. `limits: {backtrack_steps: 1000000}` allows them in every pattern of
the configuration:

| Pattern | Use |
|---|---|
| `login(?!.*success)` | a text without another text after it |
| `(?<=user=)\w+` | a value after a text that is not part of the match |
| `(\w+) \1` | the same text twice |

The number is the most steps that one record, one run of an op or a classifier,
or one test of a condition may take.
One million steps take a few milliseconds whatever the length of the record. A
record that needs more is `malformed`, an op or a classifier that needs more
gives no value, and a condition that needs more does not hold, so that one
record cannot hold up the others. Patterns without these
constructs are matched as before, in linear time.

A pattern with look-around usually needs 3 to 12 steps for each character of a
long record. A pattern with a backreference, such as `(\w+)-\1`, can need far
more and is the likely one to reach the limit. The rules are in
[syntax/regex.md](../specification/syntax/regex.md#backtracking-patterns).

## Checks between sections

After each section is built, the sections are checked against each other.
`moldette check` prints the findings; an error fails the build and a warning
does not. The findings are listed in
[configuration.md](../specification/configuration.md#checks-between-sections).

## Example records

A check of the sections cannot tell that a rule applies to the wrong records.
`moldette test` finds that with example records and the values expected for
them, in a file apart from the configuration. This file is for the
configuration of [Classifiers](#classifiers):

```yaml examples
- name: payment timeout
  record: '{"host":"web-02","service":"payment","message":"request timed out"}'
  fields: {error_code: E-201, level: 4}
- record: '{"host":"web-04","service":"mail","status":200,"message":"sent"}'
  fields: {error_code: NONE, level: null}
- record: '{"host":"web-05"'
  status: malformed
```

```bash
moldette test event.yaml event-examples.yaml
```

| Key | Value |
|---|---|
| `record` | the text of one record; required |
| `fields` | output fields and the value expected of each; other fields are not compared |
| `status` | the status expected of the response, `ok` when left out; only `ok` goes with `fields` |
| `name` | a name for the messages |

- `null` means that the field has no value. A list field takes a list.
- A value is compared after it is read as the type of the field: `1.50` and
  `1.5` are the same `float`, and a `string` takes the text as written, so
  `0300` needs no quotes.
- The line break at the end of a YAML block (`|`) is not part of the record.
- A name that is not in the output schema is an error, as a misspelled field
  would otherwise pass with `null`.

A file whose name ends in `.json` is read as JSON. If the pattern of the first
rule is changed to `disk.*full|out`, the first example gets the values of that
rule:

```text
failed: event-examples.yaml: `payment timeout` at line 1
  error_code: expected "E-201", got "E-101"
  level: expected 4, got 3
  applied: mapper.classifiers[0].rules[0], pattern `disk.*full|out`
rule without an example: mapper.classifiers[0].rules[1], pattern `timed? ?out`
rule without an example: mapper.classifiers[0].rules[2]
3 examples: 2 passed, 1 failed; 2 of 3 classifier rules without an example
```

The exit status is 3 when an example fails. The rules without an example are
only listed; with `--require-all-rules` they give status 3 as well. The list
holds the rules of `classifiers` and not those of the op `classify`, whose
values are compared all the same. `--reference-time` sets the reference time of
every example.

## Formats and ops registered by programs

A program can register parser formats and ops in a `Registry` passed to
`Config::build`. A registered format takes the other keys of its parser
section as arguments, and a registered op takes the keys of its map in `via`.
The registered constructor reads its arguments, and keys it leaves unread are
rejected. Built-in names cannot be registered. The command and the sidecar
provide only the built-in formats and ops.
