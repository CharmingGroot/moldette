# Expressions

Status: Draft\
Version: 0.24\
Date: 2026-12-28

## Scope

This document defines the expressions of the `mapper` section (#341): the text
of `expr`, which gives the value of a rule, and of a `when` written as a text,
which gives a condition.

## Out of scope

Where a rule takes an expression, defined in `mapper.md`. The syntax of
regular expressions, defined in `syntax/regex.md`, and of `timestamp` formats,
defined in `syntax/timestamps.md`.

## Terminology

- **expression**: a text that gives one value for a record.
- **field**: a field that the rule or the classifier with the expression can
  read (`mapper.md`).
- **literal**: a value written in the expression.
- **absent**: the state of an expression without a value because a field it
  needs is not in the record.
- **failed**: the state of an expression without a value because a function or
  an operator could not handle the values it was given. It has a cause.

An expression gives a value, is absent, or has failed. It changes nothing and
gives the same result for the same record.

## Syntax

```text
Expression ::= And ( '||' And )*
And        ::= Relation ( '&&' Relation )*
Relation   ::= Coalesce ( Comparison Coalesce | 'in' List )?
Comparison ::= '==' | '!=' | '<' | '<=' | '>' | '>='
Coalesce   ::= Sum ( '??' Sum )*
Sum        ::= Product ( ( '+' | '-' ) Product )*
Product    ::= Unary ( ( '*' | '/' | '%' ) Unary )*
Unary      ::= Literal | ( '!' | '-' ) Unary | Primary
Primary    ::= Field | Call | '(' Expression ')'
Call       ::= Name '(' Arguments? ')'
Arguments  ::= Expression ( ',' Expression )* ( ',' Named )*
             | Named ( ',' Named )*
Named      ::= Name '=' ( Literal | List )
List       ::= '[' Literal ( ',' Literal )* ']'
Literal    ::= '-'? Number | Text | 'true' | 'false'
Field      ::= Name | Quoted
```

- Spaces, tabs, line feeds and carriage returns between the parts are ignored.
- The operators of one line of the grammar group from the left. Comparisons do
  not chain, so `1 < a < 9` MUST be rejected.
- `??` groups before a comparison, so `int(a) ?? 0 > 100` is
  `(int(a) ?? 0) > 100`.
- A `-` before a number is part of the literal when the grammar allows both
  readings.
- Parentheses only group. `(1)` is the literal `1` where a function needs a
  literal.

### Names and fields

```text
Name   ::= [A-Za-z_] [A-Za-z0-9_]*
Quoted ::= '`' ( Character | Escape )+ '`'
```

A name before `(` is a function, and any other name is a field, so a function
and a field MAY have the same name. A field with another name is written in
backticks, such as `` `order id` ``.

The words `and`, `between`, `case`, `false`, `if`, `in`, `is`, `let`, `like`,
`not`, `null`, `or` and `true` are reserved. A field with such a name is
written in backticks.

### Numbers

```text
Number  ::= Integer | Decimal
Integer ::= '0' | [1-9] [0-9]*
Decimal ::= Integer '.' [0-9]+ Exp? | Integer Exp
Exp     ::= [eE] [+-]? [0-9]+
```

An `Integer` has the type `int` and MUST be in the range of the type, its `-`
included. A `Decimal` has the type `float`, is the closest double, and MUST
NOT be infinite. A number MUST NOT be followed directly by a letter, a digit
or `_`.

### Texts

```text
Text   ::= '"' ( Character | Escape )* '"' | "'" ( Character | Escape )* "'"
         | 'r"' Character* '"' | "r'" Character* "'"
Escape ::= '\' ( '\' | '"' | "'" | '`' | 'n' | 'r' | 't' | 'u{' HexDigit+ '}' )
```

`Character` is any character except the one that ends the text and, without
the `r`, `\`. `\n`, `\r` and `\t` are a line feed, a carriage return and a
tab, and `\u{...}` is the Unicode scalar value of one to six hex digits. Any
other escape MUST be rejected. With the `r`, a `\` is a character of the text,
as in `r"\d+"`.

## Types

An expression has one of the types of `core.md`: `string`, `int`, `float`,
`bool`, `timestamp` or `ip`. The type follows from the text of the expression
alone, and a type that an operator or a function does not take MUST be
rejected when the configuration is built. A field has the type `string`.

Where one side is an `int` and the other a `float`, the `int` is converted to
the closest double, with ties rounded to the even significand. No other type
is converted without a function.

## Operators

| Operator | Takes | Gives |
|---|---|---|
| `+` `-` `*` | two numbers | `int` for two `int`, or else `float` |
| `/` | two numbers | `float`; an `int` is converted first |
| `%` | two `int` | the remainder of the division rounded toward zero, with the sign of the left side |
| `-a` | a number | the number with the other sign |
| `==` `!=` | two values of one type, or two numbers | `bool` |
| `<` `<=` `>` `>=` | two numbers, or two `timestamp` | `bool` |
| `a in [...]` | a value and literals that `==` compares with it | `true` when it is equal to one of them |
| `&&` `\|\|` `!` | `bool` | `bool` |
| `a ?? b` | two values of one type, or two numbers | `a`, or `b` when `a` has no value; `float` for an `int` and a `float` |

An `int` operation whose result is out of the range of `int`, a `float`
operation whose result is not finite, and `%` by zero fail. `+` does not take
texts: `concat` joins them.

Texts are equal when they are the same characters, `timestamp` values when
they are the same instant, whatever their offsets, and `ip` values when they
are the same address of the same version. `0.0` and `-0.0` are equal.

## Functions

An argument in *italics* MUST be a literal.

| Function | Gives |
|---|---|
| `int(a)` | a `string` converted as the field type `int`; an `int` as is; a `float` without a fraction and in the range of `int` |
| `float(a)` | a `string` converted as the field type `float`; an `int` converted to the closest double; a `float` as is |
| `bool(a)`, `ip(a)` | a `string` converted as the field type |
| `timestamp(a)` | a `string` converted as the field type |
| `timestamp(a, formats=`*list*`, ...)` | a `string` read as the op `timestamp` does; `year`, `offset` and `time_zone` are optional |
| `string(a)` | the text of a value of any type |
| `trim(a)`, `lowercase(a)`, `uppercase(a)`, `empty_as_none(a)` | what the op of this name gives for a `string` |
| `split(a, `*separator*`, `*index*`)` | the same |
| `extract(a, `*pattern*`)`, `replace(a, `*pattern*`, `*with*`)` | the same |
| `concat(a, ...)` | one or more `string` joined |
| `matches(a, `*pattern*`)` | `bool`: whether the pattern matches anywhere in a `string` |
| `round(a)`, `floor(a)`, `ceil(a)` | `int`: a number rounded to the closest integer, down, or up; an `int` as is |
| `round(a, `*digits*`)` | `float`: a number rounded to `digits` decimal places, 0 to 15; an `int` is converted first |
| `seconds_between(from, to)` | `float`: the seconds from one `timestamp` to another, negative when `to` is earlier |
| `min(a, b, ...)`, `max(a, b, ...)` | the least or the greatest of two or more numbers: an `int` for `int` arguments, or else a `float` |
| `abs(a)` | a number without its sign, of the same type |
| `pow(base, exponent)` | `float`: a number raised to a power; an `int` is converted first |
| `if(c, a, b)` | `a` when the `bool` `c` is `true`, `b` when it is `false`; `a` and `b` are of one type, or two numbers, as for `??` |
| `exists(field)` | `bool`: whether the field is in the record; it takes the name of a field |

- The ops and the values their arguments accept are defined in `mapper.md`.
  An argument that the op rejects MUST be rejected here.
- `formats` is a list of texts, `year` an `int`, and `offset` and `time_zone`
  are texts. Only `timestamp` takes named arguments. A name MUST NOT repeat,
  and the others need `formats`.
- `string` gives the text that a response writes for a `float`, an `ip` or a
  `timestamp`, without quotes (`syntax/values.md`, `syntax/timestamps.md`), the
  decimal digits of an `int`, and `true` or `false`.
- `round` rounds the exact value of the double. A value exactly between two
  results is rounded away from zero. With `digits`, the result is the closest
  double, and `0.0` rather than `-0.0`. So `round(2.675, 2)` is `2.67`, as the
  double is less than 2.675, and `round(0.125, 2)` is `0.13`.
- `floor` gives the greatest integer that is not above the value, and `ceil`
  the least that is not below it. So `floor(-2.1)` is `-3`.
- `round` without `digits`, `floor` and `ceil` fail when the result is out of
  the range of `int`.
- `seconds_between` gives the double closest to the exact difference of the
  two instants, their nanoseconds included. The offsets do not matter.
- `min` and `max` convert each `int` to the closest double when one argument
  is a `float`. Of equal arguments they give the first, so `min(0.0, -0.0)` is
  `0.0`.
- `abs` fails for the least `int`, whose result is out of the range of `int`.
  `abs(-0.0)` is `0.0`.
- `pow` gives the double that the function `pow` of FreeBSD msun (`e_pow.c`)
  gives for the two doubles, on every platform. `pow(0, 0)` is `1.0`. It fails
  when the result is not a finite number, as for `pow(-8, 0.5)`, `pow(0, -1)`
  and `pow(10, 400)`.
- The limits of `syntax/regex.md` apply to the patterns. Each call takes at
  most `backtrack_steps` steps for one record.

## Values that are missing

A field that is not in the record is absent. An empty text is a value.

A function or an operator that cannot give a value fails. The cause is:

| Cause | When |
|---|---|
| `type` | `int`, `float`, `bool`, `ip` or `timestamp` without `formats` cannot convert the value |
| the name of the function, such as `extract` | another function gives no value; for `matches`, the steps ran out |
| the operator, such as `+` | an arithmetic operator fails |

A missing value goes through the expression as follows:

| Expression | Result |
|---|---|
| an operator or a function not listed below | the state of the first operand or argument, from the left, without a value |
| `a ?? b` | `a` when it has a value, or else `b`; when `b` is absent, the state of `a` |
| `a && b` | `false` when one side is `false`; or else the state of the first side without a value |
| `a \|\| b` | `true` when one side is `true`; or else the state of the first side without a value |
| `if(c, a, b)` | the state of `c` when it has no value, or else that of the argument chosen |
| `exists(field)` | always a value |

So `!(status == "paid")` is absent, and not `true`, when `status` is not in the
record.

## Limits

- An expression has at most 65,536 bytes in UTF-8.
- An expression is at most 64 levels deep. A literal and a field are one level.
  An operator, a call and a pair of parentheses are one level more than the
  deepest of their operands, arguments or content. As operators group from the
  left, `a + b + c` is three levels deep. A chain of `&&`, or of `||`, is one
  level however long it is, so `a && b && c` is two levels deep.
- An expression has at most 1,000 nodes. Each literal, those of lists
  included, each field, each operator and each call is one, and `in` with its
  list is one and its literals.

## Errors

A rejected expression is a configuration error with the key path of the `expr`
or the `when`, and one of these kinds:

| Kind | Expression |
|---|---|
| `syntax` | not written in the syntax above |
| `type` | an operator or a function with a type it does not take, or a result that the rule does not take (`mapper.md`) |
| `argument` | a function that does not exist, another number of arguments, an unknown, repeated or missing named argument, an argument that is not a literal or not the name of a field where one is needed, or a value the function rejects |
| `limit` | beyond a limit of this document |
| a kind of `syntax/regex.md` | a pattern that is rejected |

The kind of an expression with one problem is the same in every
implementation; the message is not. When it has more than one, an
implementation MAY report any of their kinds.

## Reference cases

`reference-cases/expression.tsv` holds expressions and their results; it
decides the cases this document leaves open.
