# Configuration examples

Each directory holds a configuration, an input and the output of `moldette
run` for that input. The keys are defined in `specification/`. CI
runs every example and compares the output.

| Directory | Input | Command |
|---|---|---|
| `access-log` | nginx access log, `combined` format | `moldette run access-log/config.yaml access-log/input.log` |
| `syslog` | syslog lines in the BSD format (RFC 3164) | `moldette run --reference-time 2026-11-20T00:00:00+09:00 syslog/config.yaml syslog/input.log` |
| `json-api` | a JSON array of orders returned by an API | `moldette run --records json json-api/config.yaml json-api/input.json` |
| `csv-export` | order lines exported as CSV | `moldette run csv-export/config.yaml csv-export/input.csv` |
| `payment-events` | JSON events of several types, one per line | `moldette run payment-events/config.yaml payment-events/input.ndjson` |

The last input of each example shows a record that does not fit: a request
line that is not HTTP, a line without a priority, an amount that is not a
number, a quantity that is not an integer, or an event of a type without a
rule.

BSD syslog lines carry no year and no offset. The `syslog` configuration gives
the offset to the `timestamp` op, and `--reference-time` gives the year that
puts each line closest to that time. The `csv-export`
configuration names the columns, and `header: true` checks them against the
header row. The `payment-events` configuration takes the amount from a
different field for each type of event, with a `when` on each rule.
