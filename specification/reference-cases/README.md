# Reference cases

Results of the reference implementation in `../../rust` that other
implementations compare with. Each file decides the cases that the document
next to it in the table leaves open.

| File | Content | Document |
|---|---|---|
| `regex.tsv` | patterns, whether they can match the empty text, texts, and the matches and capture groups found | `../syntax/regex.md` |
| `backtrack.tsv` | patterns that need backtracking, written by hand and generated, texts, the capture groups found with 20,000 steps allowed, or `"limit"`, and the steps taken | `../syntax/regex.md` |
| `mapper.tsv` | texts and what each field type converts them to, and what the `replace` op writes | `../syntax/values.md`, `../syntax/timestamps.md`, `../mapper.md` |
| `expression.tsv` | records, expressions and the value, state or error each gives for a field type | `../expression.md` |
| `timestamp.tsv` | formats of the `timestamp` op, texts and the times read | `../syntax/timestamps.md` |
| `parser.tsv` | parser specs, records and the fields read | `../parser.md`, `../syntax/json.md` |
| `spec.tsv` | values and the JSON text written for them | `../syntax/values.md`, `../syntax/timestamps.md`, `../syntax/json.md` |
| `config.tsv` | configurations of the documentation, the examples and the conformance cases, changes to their lines, and the outcome of reading each | `../configuration.md` |
| `framing.tsv` | random inputs and how they are split into records, whole and in chunks of three bytes | `../framing.md` |
| `unicode/` | the Unicode tables of `regex-syntax`, the case mappings of the Unicode Character Database (`case.tsv`), and the scripts that write them | `../syntax/regex.md`, `../mapper.md` |
| `encoding/` | the labels and indexes of the WHATWG Encoding Standard as `encoding_rs` decodes them, its version, and the license of the standard | `../framing.md` |

The files are written from `../../rust` with `moldette-reference-cases`:

```bash
cargo run -p moldette-reference-cases -- regex > ../specification/reference-cases/regex.tsv
cargo run -p moldette-reference-cases -- backtrack > ../specification/reference-cases/backtrack.tsv
cargo run -p moldette-reference-cases -- mapper > ../specification/reference-cases/mapper.tsv
cargo run -p moldette-reference-cases -- expression > ../specification/reference-cases/expression.tsv
cargo run -p moldette-reference-cases -- timestamp > ../specification/reference-cases/timestamp.tsv
cargo run -p moldette-reference-cases -- parser > ../specification/reference-cases/parser.tsv
cargo run -p moldette-reference-cases -- spec > ../specification/reference-cases/spec.tsv
cargo run -p moldette-reference-cases -- config > ../specification/reference-cases/config.tsv
cargo run -p moldette-reference-cases -- framing > ../specification/reference-cases/framing.tsv
```

CI compares these nine files with what the tool writes.

After a change of the `encoding_rs` version locked in `../../rust/Cargo.lock`,
write the encoding tables again, then `framing.tsv`:

```bash
cargo run -p moldette-reference-cases -- encoding ~/.cargo/registry/src/*/encoding_rs-<version> ../specification/reference-cases/encoding
```

After a change of the `regex-syntax` version locked in `../../rust/Cargo.lock`,
write the tables again, then `regex.tsv`:

```bash
python3 ../specification/reference-cases/unicode/generate_unicode_tables.py ~/.cargo/registry/src/*/regex-syntax-<version>/src ../specification/reference-cases/unicode/unicode.bin
```

When the Unicode version of those tables changes, download `UnicodeData.txt`
and `SpecialCasing.txt` of that version from
`https://www.unicode.org/Public/<version>/ucd/` into a directory, write the
case mappings again from it, then `mapper.tsv`. The script also writes the
mappings that `moldette-mapper` compiles in (#209):

```bash
python3 ../specification/reference-cases/unicode/generate_case_tables.py <ucd directory>
```
