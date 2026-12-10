package io.github.charminggroot.moldette.mapper

import io.github.charminggroot.moldette.core.Context
import io.github.charminggroot.moldette.core.SpecException
import io.github.charminggroot.moldette.regex.RegexSyntaxException
import io.github.charminggroot.moldette.regex.RustRegex

/**
 * A value conversion defined by the caller and added to a rule with
 * [Rule.via].
 *
 * An op is a pure function of its text: it returns `null` for text it cannot
 * handle (#5). An exception is not caught and reaches the caller of
 * [MapperSpec.map] or [MapperSpec.explain] (#15).
 */
public interface Op {
    /** The name recorded for the op by [MapperSpec.explain]. */
    public val name: String

    /** Returns the converted text, or `null` when the op cannot handle `text`. */
    public fun apply(text: String): String?
}

/** What the `lookup` op writes for a text that is not in its table (#95). */
public sealed interface Unmatched {
    /** No value, so the field is reported as emptied (#5). */
    public data object Absent : Unmatched

    /** This value. */
    public data class Value(public val value: String) : Unmatched

    /** The text itself. */
    public data object Keep : Unmatched
}

internal sealed interface DeclaredOp {
    data object Trim : DeclaredOp

    data class Split(val separator: Int, val index: Int) : DeclaredOp

    data class SplitAll(val separator: Int) : DeclaredOp

    data class Extract(val pattern: String) : DeclaredOp

    data class Lookup(val table: List<Pair<String, String>>, val unmatched: Unmatched) : DeclaredOp

    data class Timestamp(val formats: List<String>, val defaults: TimestampDefaults) : DeclaredOp

    data class Classify(val rules: List<Pair<String, String>>, val default: String?) : DeclaredOp

    data object EmptyAsNone : DeclaredOp

    /** Equal only to itself, as each [Rule.via] call adds a new one. */
    class Custom(val op: Op) : DeclaredOp

    fun compile(): CompiledOp =
        when (this) {
            Trim -> CompiledOp.Trim
            is Split -> {
                if (index < 0) throw invalidArgument("split.index", index.toString())
                CompiledOp.Split(String(Character.toChars(separator)), index)
            }
            is SplitAll -> CompiledOp.SplitAll(String(Character.toChars(separator)))
            is Extract -> {
                val regex = compileRegex(pattern, "extract.pattern")
                if (regex.captureCount != 2) throw invalidArgument("extract.pattern", pattern)
                CompiledOp.Extract(regex)
            }
            is Lookup -> {
                val compiled = LinkedHashMap<String, String>()
                for ((key, value) in table) compiled.putIfAbsent(key, value)
                CompiledOp.Lookup(compiled, unmatched)
            }
            is Timestamp -> {
                if (formats.isEmpty()) throw invalidArgument("timestamp.formats", "")
                val compiled =
                    formats.map {
                        try {
                            parseTimeFormat(it)
                        } catch (e: FormatException) {
                            throw invalidArgument("timestamp.formats", it)
                        }
                    }
                val (year, offset) = defaults.compile()
                CompiledOp.Timestamp(TimeReader(compiled, year, offset))
            }
            is Classify -> {
                if (rules.isEmpty()) throw invalidArgument("classify.rules", "")
                val patterns =
                    rules.map { (pattern, _) -> compileRegex(pattern, "classify.pattern") }
                CompiledOp.Classify(patterns, rules.map { it.second }, default)
            }
            EmptyAsNone -> CompiledOp.EmptyAsNone
            is Custom -> CompiledOp.Custom(op)
        }
}

private fun compileRegex(
    pattern: String,
    name: String,
): RustRegex =
    try {
        RustRegex.compile(pattern)
    } catch (e: RegexSyntaxException) {
        throw SpecException.InvalidPattern(name, pattern, e.kind)
    }

internal fun invalidArgument(
    name: String,
    value: String,
): SpecException = SpecException.InvalidArgument(name, value)

internal sealed interface CompiledOp {
    val name: String

    fun apply(
        text: String,
        context: Context,
    ): String?

    data object Trim : CompiledOp {
        override val name: String get() = "trim"

        override fun apply(
            text: String,
            context: Context,
        ): String = rustTrim(text)
    }

    class Split(
        private val separator: String,
        private val index: Int,
    ) : CompiledOp {
        override val name: String get() = "split"

        override fun apply(
            text: String,
            context: Context,
        ): String? {
            var start = 0
            for (i in 0..<index) {
                val next = text.indexOf(separator, start)
                if (next < 0) return null
                start = next + separator.length
            }
            val end = text.indexOf(separator, start)
            return if (end < 0) text.substring(start) else text.substring(start, end)
        }
    }

    /** Splits a list field into items; [items] does the splitting. */
    class SplitAll(
        val separator: String,
    ) : CompiledOp {
        override val name: String get() = "split"

        override fun apply(
            text: String,
            context: Context,
        ): String = text
    }

    class Extract(
        private val regex: RustRegex,
    ) : CompiledOp {
        override val name: String get() = "extract"

        override fun apply(
            text: String,
            context: Context,
        ): String? {
            val matcher = regex.compiled.matcher(text)
            return if (matcher.find()) matcher.group(1) else null
        }
    }

    class Lookup(
        private val table: Map<String, String>,
        private val unmatched: Unmatched,
    ) : CompiledOp {
        override val name: String get() = "lookup"

        override fun apply(
            text: String,
            context: Context,
        ): String? =
            table[text] ?: when (unmatched) {
                Unmatched.Absent -> null
                is Unmatched.Value -> unmatched.value
                Unmatched.Keep -> text
            }
    }

    class Timestamp(
        val reader: TimeReader,
    ) : CompiledOp {
        override val name: String get() = "timestamp"

        override fun apply(
            text: String,
            context: Context,
        ): String? = reader.read(text, context.reference)?.rfc3339()
    }

    class Classify(
        private val patterns: List<RustRegex>,
        private val values: List<String>,
        private val default: String?,
    ) : CompiledOp {
        override val name: String get() = "classify"

        override fun apply(
            text: String,
            context: Context,
        ): String? {
            val index = patterns.indexOfFirst { it.compiled.matcher(text).find() }
            return if (index >= 0) values[index] else default
        }
    }

    data object EmptyAsNone : CompiledOp {
        override val name: String get() = "empty_as_none"

        override fun apply(
            text: String,
            context: Context,
        ): String? = text.ifEmpty { null }
    }

    class Custom(
        private val op: Op,
    ) : CompiledOp {
        override val name: String get() = op.name

        override fun apply(
            text: String,
            context: Context,
        ): String? = op.apply(text)
    }
}

/** The items of a list field: the text split by the list op, or the text alone. */
internal fun items(
    text: String,
    listOp: CompiledOp?,
): List<String> = if (listOp is CompiledOp.SplitAll) text.split(listOp.separator) else listOf(text)
