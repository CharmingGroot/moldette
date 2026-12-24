package io.github.charminggroot.moldette.parser

import io.github.charminggroot.moldette.core.Malformed

/** The format of a raw record. */
public sealed interface Format {
    public data object Json : Format

    /** Columns separated by the code point `delimiter`, quoted with `"`. */
    public data class Delimited(public val delimiter: Int) : Format {
        public constructor(delimiter: Char) : this(delimiter.code)
    }

    /** A regular expression in the syntax of the Rust `regex` crate, whose named groups are the paths. */
    public data class Regex(public val pattern: String) : Format

    /**
     * `key=value` pairs, with code point delimiters. Where a value without
     * quotes ends is set with [ParserSpec.Builder.valueEnd].
     */
    public data class Kv(public val pairDelimiter: Int, public val keyValueDelimiter: Int) : Format {
        public constructor(pairDelimiter: Char, keyValueDelimiter: Char) : this(pairDelimiter.code, keyValueDelimiter.code)
    }

    /**
     * Any text. The only path is `text`, the whole record without its trailing
     * line break, and no record is malformed (#334).
     */
    public data object Text : Format

    /** A caller-defined format. Equal only to itself. */
    public class Custom internal constructor(
        internal val parser: Parser<*>,
    ) : Format

    public companion object {
        @JvmStatic
        public fun custom(parser: Parser<*>): Format = Custom(parser)
    }
}

internal val Format.name: String
    get() =
        when (this) {
            Format.Json -> "json"
            is Format.Delimited -> "delimited"
            is Format.Regex -> "regex"
            is Format.Kv -> "kv"
            Format.Text -> "text"
            is Format.Custom -> parser.name
        }

/** Where a value without quotes ends in the `kv` format. */
public enum class ValueEnd {
    /** At the first pair delimiter. */
    PAIR_DELIMITER,

    /**
     * Before the pair delimiters that precede the next key, a word directly
     * followed by a key-value delimiter, or at the end of the record without
     * the pair delimiters there. The value may contain pair delimiters, and a
     * word without a value after it is part of it (#330).
     */
    NEXT_KEY,
}

/**
 * A format defined by the caller and added with [Format.custom].
 *
 * Paths are resolved once when the spec is built. `read` receives the record
 * without its trailing line break and fills `values` with one text, or
 * `null`, per path. An exception is not caught and reaches the caller of
 * [ParserSpec.parse].
 */
public interface Parser<P : Any> {
    public val name: String

    /** The resolved form of `path`, or `null` when the format has no such path. */
    public fun path(path: String): P?

    /** Fills `values`; returns `null`, or the reason the record does not match the format. */
    public fun read(
        raw: String,
        paths: List<P>,
        values: Array<String?>,
    ): Malformed?
}

/** The outcome of [ParserSpec.parse]: the fields of the record, or why it does not match its format. */
public sealed interface ParseResult {
    public data class Ok(public val record: io.github.charminggroot.moldette.core.FieldRecord) : ParseResult

    public data class Malformed(public val malformed: io.github.charminggroot.moldette.core.Malformed) : ParseResult
}

/** Ends a read with the reason the record does not match its format. */
internal class MalformedException(
    val reason: String,
) : Exception(reason, null, false, false)

internal fun malformed(reason: String): Nothing = throw MalformedException(reason)
