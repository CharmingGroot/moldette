# Rows from the program's own reader

A program that already reads CSV files with its own reader can use the mapper
and resp layers without the parser layer: it gives each row to the mapper as a
field record of named cells. This directory holds the configuration, two
inputs and the expected output of that example. The reader keeps what it
already handles, such as quoted line breaks and columns in any order.

The syntax of a file stays with that reader: whether a quote is closed, where
a row ends and how many cells it has. The mapper and resp layers see the
cells of a row and nothing of the file. `read_rows` in the example stands for
the reader and reports none of these.

| File | Content |
|---|---|
| `orders.yaml` | a schema, a `mapper` and a `resp` section; no `parser` section |
| `store.csv`, `web.csv` | two exports of orders with other columns, in another order |
| `expected.ndjson` | the responses to the rows of both inputs |

The Rust program is `rust/examples/reader-rows`, and
`kotlin/moldette/src/test/kotlin/io/github/charminggroot/moldette/ReaderRowsTest.kt`
does the same in Kotlin. Both compare their output with `expected.ndjson`.

```bash
cd rust
cargo run -p moldette-reader-rows-example
cargo test -p moldette-reader-rows-example
```

## What the program does

1. At start it builds the configuration once and fails on an error of the
   configuration check. The source fields the rules read come from the
   lineage of the configuration.
2. For each input it compares the header with those source fields once and
   keeps the position of each column. Two inputs with their columns in another
   order share the one mapping.
3. For each row it puts the cells of those columns into a field record,
   borrowed, and gives the record to the mapper and the mapped fields to resp.
   The response goes to the caller as it is: `missing_required` and `emptied`
   are not turned into empty rows.

## What the program decides

The library does not see the file, so these are choices of the program. The
example makes each of them in one function.

| Case | In the example |
|---|---|
| header names | compared with the source names of the rules without surrounding whitespace and case |
| columns in another order, columns no rule reads | accepted |
| two columns for one source field | the input fails before its first row |
| two columns of one name that no rule reads | accepted, as neither is read |
| a source field in neither list of the program, or a listed one that no rule reads | the program fails at start, so a name misspelled in a rule is found before any input |
| a required source column missing | the input fails before its first row |
| an optional source column missing | reported once for the input; its fields have no value |
| a row shorter than the header | the missing cells are fields without a value |
| a row that lacks a delimiter in the middle | not told from a shorter row: its cells fill the columns from the left, so a value lands in the column before its own. A program whose rows must have the width of the header compares the two before it asks for the response |
| an empty cell | a field without a value |
| whitespace around a value | left to the `trim` op of each rule |
| a value that does not convert, such as `many` for an integer | the field is in `emptied` of the response |

Which source columns an input must have is a list of the program. It cannot
come from the `required` fields of the schema: `customer` is required and
filled from `customer id` or, as a `fallback`, from `customer email`, so
neither column is required by itself.

## Empty cells, `coalesce`, `fallback` and `template`

`coalesce` and `fallback` go on to the next source only when a field has no
value, and an empty text is a value. The example leaves empty cells out of
the field record, as `empty_as_none: true` of a `parser` section does. With
the row `A-2,,bo@example.com,,555-0142`:

| Empty cells | `customer` | `contact` | `reference` |
|---|---|---|---|
| left out | `bo@example.com`, from the fallback | `555-0142`, the second source of `coalesce` | no value, as `customer id` is missing |
| kept | an empty text, which satisfies `required` | an empty text | `A-2/` |

The op `empty_as_none` of a rule does not help here: ops run on the source a
rule has already chosen, so the field ends without a value instead of reading
the next source. A `template` reads the cells as they are, before any op, as
`A-3/ C-102 ` in the expected output shows.
