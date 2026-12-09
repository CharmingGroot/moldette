# Values

Status: Draft\
Version: 0.9\
Date: 2026-12-10

## Scope

This document defines which text converts to the field types `int`, `float`,
`bool` and `ip`, and the text a response writes for a float and an IP
address. Timestamps are defined in `timestamps.md`.

## Out of scope

The text that `string` accepts, which is any text.

## Terminology

- **digit**: one of the ASCII characters `0` to `9`.
- **hex digit**: a digit or one of `a` to `f` and `A` to `F`.

The whole text MUST match; no whitespace is allowed around it.

## int

```text
Int  ::= Sign? Digit+
Sign ::= '+' | '-'
```

The value is the decimal integer, and it MUST be within the range of a 64-bit
signed integer, -9223372036854775808 to 9223372036854775807. Leading zeros
are allowed, and `-0` is 0.

## float

The text, lowercased, matches this grammar:

```text
Float  ::= Sign? Number
Number ::= ( Digit+ | Digit+ '.' Digit* | Digit* '.' Digit+ ) Exp?
Exp    ::= 'e' Sign? Digit+
```

The value is the IEEE 754 double closest to the decimal number, with ties
rounded to the even significand. A number whose closest double is infinite is
refused. `inf`, `infinity` and `nan` are refused. A negative number that
rounds to zero is `-0.0`.

## bool

`true` or `false`, in lower case.

## ip

An IPv4 address, or else an IPv6 address.

- IPv4: four decimal numbers from 0 to 255 separated by `.`, each of one to
  three digits, and without a leading zero unless the number is `0`.
- IPv6: eight groups of one to four hex digits separated by `:`. One `::` MAY
  stand for one or more groups of zeros. The last two groups MAY be written as
  an IPv4 address, which then cannot come before `::`. A zone, such as `%eth0`,
  is not allowed.

## Floats in a response

A float is written with the fewest significant digits that read back as the
same double. With `E` the decimal exponent of its first significant digit:

- From -5 to 15, it is written without an exponent, with at least one digit
  after the point: `25.5`, `40.0`, `12340000000.0`, `0.00001`.
- Otherwise it is written as one digit, then a point and the other digits if
  there are any, then `e`, the sign of the exponent and the exponent without
  leading zeros: `1e+16`, `1.5e+300`, `1e-6`, `2.220446049250313e-16`.
- Zero is `0.0`, and a negative value starts with `-`, `-0.0` included.

## IP addresses in a response

An IPv4 address is written as four decimal numbers without leading zeros. An
IPv6 address is written in lower case, each group without leading zeros, with
the longest run of two or more zero groups, the first of runs of equal length,
written as `::`. An IPv4-mapped address (`::ffff:0:0/96`) is written as
`::ffff:` followed by the IPv4 address.

## Reference cases

`../reference-cases/mapper.tsv` holds texts and what the reference
implementation converts them to, and `../reference-cases/spec.tsv` the JSON
text it writes for values; they decide the cases this document leaves open.
