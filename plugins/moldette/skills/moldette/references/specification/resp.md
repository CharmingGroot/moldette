# Resp

Status: Draft\
Version: 0.21\
Date: 2026-12-24

## Scope

This document defines the `resp` section: how the mapped record is checked
against one schema and which status its response has.

## Out of scope

The statuses and the members of a response, defined in `core.md`.

## Terminology

- **strict mode**: `strict: true`, in which an emptied field fails the record.

## Section

| Key | Value | Required |
|---|---|---|
| `schema` | `{name, version}` of an entry of `schemas`, the same as `mapper.schema` | yes |
| `strict` | `true` to fail records with emptied fields | no, `false` |

## Status

The first row that applies gives the status of the response.

| Status | When |
|---|---|
| `malformed` | the parser cannot read the record |
| `missing_required` | a required field that is not deprecated has no value |
| `emptied` | in strict mode, a field is emptied |
| `ok` | otherwise |

`missing_required` lists the missing fields in schema order, and the emptied
fields as `emptied` does, in strict mode or not. `emptied` lists
the emptied fields in schema order, followed by the emptied items of list
fields (`name[index]`) in the order the mapper reports them. Both keep the
cause of each. `ok` keeps the mapped record, with its emptied fields and items
and their causes.

## Errors

A `resp.schema` that differs from `mapper.schema` rejects the configuration
(`configuration.md`).
