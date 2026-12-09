# Specification

What every implementation of moldette shares (#197).

| Directory | Content |
|---|---|
| `conformance` | configurations, inputs and the responses every implementation must give for them |
| `reference-cases` | results of the reference implementation in `../rust`, per layer, that other implementations compare with, and the Unicode tables of the regular expression syntax |

The behavior that the cases follow is described in
`../docs/CONFIGURATION.md`. `reference-cases` is written by
`rust/tools/reference-cases`; `../kotlin/README.md` gives the command for each
file.
