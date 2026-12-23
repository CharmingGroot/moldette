package io.github.charminggroot.moldette.mapper

/** The methods that add an op, applied in the order they are called. */
public abstract class OpMethods<T> internal constructor() {
    internal abstract fun push(op: DeclaredOp): T

    /** Removes leading and trailing whitespace. */
    public fun trim(): T = push(DeclaredOp.Trim)

    /** Splits the text on the code point `separator` and keeps the part at the zero-based `index`. */
    public fun split(
        separator: Int,
        index: Int,
    ): T = push(DeclaredOp.Split(separator, index))

    /** Splits the text on `separator` and keeps the part at the zero-based `index`. */
    public fun split(
        separator: Char,
        index: Int,
    ): T = split(separator.code, index)

    /**
     * Splits the text on the code point `separator` into the items of a list
     * field; the ops after it run on each item (#150). The build fails for a
     * field that is not a list and for a rule with a second `splitAll`.
     */
    public fun splitAll(separator: Int): T = push(DeclaredOp.SplitAll(separator))

    /** Like [splitAll] with a `Char` separator. */
    public fun splitAll(separator: Char): T = splitAll(separator.code)

    /**
     * Keeps the text matched by the capture group of `pattern`. The build
     * fails unless `pattern` is a valid regular expression with exactly one
     * capture group.
     */
    public fun extract(pattern: String): T = push(DeclaredOp.Extract(pattern))

    /**
     * Replaces each match of `pattern`, from the left and without overlap,
     * with `with`, where `${1}` or `${name}` is the text of a capture group
     * (empty when the group took no part in the match) and `$$` is `$`. A
     * text without a match is kept. The build fails on an invalid pattern, on
     * a pattern that can match the empty text, and on any other `$` in `with`
     * or a reference to a group the pattern does not have (#209).
     */
    public fun replace(
        pattern: String,
        with: String,
    ): T = push(DeclaredOp.Replace(pattern, with))

    /** Replaces the text with its value in `table`. The first entry wins when a key repeats. A text not in the table yields no value. */
    public fun lookup(table: List<Pair<String, String>>): T = lookupWith(table, Unmatched.Absent)

    /** Like [lookup], writing `unmatched` for a text not in the table. */
    public fun lookupWith(
        table: List<Pair<String, String>>,
        unmatched: Unmatched,
    ): T = push(DeclaredOp.Lookup(table.toList(), unmatched))

    /**
     * Replaces the text with the value of the first `(pattern, value)` rule
     * whose pattern matches anywhere in it. A text no pattern matches yields
     * no value. The build fails when `rules` is empty or a pattern is not
     * valid.
     */
    public fun classify(rules: List<Pair<String, String>>): T = push(DeclaredOp.Classify(rules.toList(), null))

    /** Like [classify], writing `default` for a text no pattern matches (#151). */
    public fun classifyWith(
        rules: List<Pair<String, String>>,
        default: String,
    ): T = push(DeclaredOp.Classify(rules.toList(), default))

    /**
     * Reads the text with the first of `formats` that matches it and writes it
     * as RFC 3339. Formats use the version 2 format description syntax of the
     * Rust `time` crate; a format without an offset reads the text as UTC, and
     * one without a time of day reads the start of the day. The build fails
     * when `formats` is empty or a format is not valid.
     */
    public fun timestamp(formats: List<String>): T = timestampWith(formats, TimestampDefaults())

    /** Like [timestamp], taking the year and the offset or time zone a format does not read from `defaults` (#95, #208). */
    public fun timestampWith(
        formats: List<String>,
        defaults: TimestampDefaults,
    ): T = push(DeclaredOp.Timestamp(formats.toList(), defaults))

    /** Treats an empty text as absent. */
    public fun emptyAsNone(): T = push(DeclaredOp.EmptyAsNone)

    /**
     * Writes the text in lowercase with the full case mappings of Unicode
     * 16.0.0, such as `ẞ` to `ß`, without language-specific mappings; a
     * capital sigma at the end of a word becomes `ς` (#209).
     */
    public fun lowercase(): T = push(DeclaredOp.Lowercase)

    /**
     * Writes the text in uppercase with the full case mappings of Unicode
     * 16.0.0, such as `ß` to `SS`, without language-specific mappings (#209).
     */
    public fun uppercase(): T = push(DeclaredOp.Uppercase)

    /** Applies a caller-defined op. Rules with custom ops are equal only when one is a copy of the other. */
    public fun via(op: Op): T = push(DeclaredOp.Custom(op))
}

/**
 * Ops applied in order to a text, with the methods of [Rule] that add one. They
 * are given to a rule with [Rule.withOps] or to a condition with
 * [Condition.withOps] (#318).
 */
@ConsistentCopyVisibility
public data class Ops private constructor(
    internal val declared: List<DeclaredOp>,
) : OpMethods<Ops>() {
    public constructor() : this(emptyList())

    override fun push(op: DeclaredOp): Ops = Ops(declared + op)
}
