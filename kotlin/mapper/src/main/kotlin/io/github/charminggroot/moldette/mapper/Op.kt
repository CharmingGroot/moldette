package io.github.charminggroot.moldette.mapper

import com.google.re2j.Matcher
import io.github.charminggroot.moldette.core.Context
import io.github.charminggroot.moldette.core.PatternErrorKind
import io.github.charminggroot.moldette.core.SpecException
import io.github.charminggroot.moldette.regex.RegexSyntaxException
import io.github.charminggroot.moldette.regex.BacktrackLimits
import io.github.charminggroot.moldette.regex.BacktrackMatcher
import io.github.charminggroot.moldette.regex.BacktrackRegex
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

/**
 * The matchers that [MapperSpec.mapWithScratch] reuses from one record to the
 * next, one for each `extract` op. Used by `Pipeline`; not part of the stable
 * API (#223).
 */
public class MapScratch internal constructor(
    internal val matchers: List<Matcher>,
)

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

    data class Replace(val pattern: String, val with: String) : DeclaredOp

    data object Lowercase : DeclaredOp

    data object Uppercase : DeclaredOp

    data class Lookup(val table: List<Pair<String, String>>, val unmatched: Unmatched) : DeclaredOp

    data class Timestamp(val formats: List<String>, val defaults: TimestampDefaults) : DeclaredOp

    data class Classify(val rules: List<Pair<String, String>>, val default: String?) : DeclaredOp

    data object EmptyAsNone : DeclaredOp

    /** Equal only to itself, as each [Rule.via] call adds a new one. */
    class Custom(val op: Op) : DeclaredOp

    fun compile(
        limits: BacktrackLimits,
        nextSlot: () -> Int,
    ): CompiledOp =
        when (this) {
            Trim -> CompiledOp.Trim
            Lowercase -> CompiledOp.Lowercase
            Uppercase -> CompiledOp.Uppercase
            is Split -> {
                if (index < 0) throw invalidArgument("split.index", index.toString())
                CompiledOp.Split(String(Character.toChars(separator)), index)
            }
            is SplitAll -> CompiledOp.SplitAll(String(Character.toChars(separator)))
            is Extract -> {
                val backtracking = compileBacktracking(pattern, "extract.pattern", limits)
                if (backtracking != null) {
                    if (backtracking.captureNames.size != 2) throw captureGroups(pattern)
                    return CompiledOp.BacktrackExtract(backtracking, limits.steps)
                }
                val regex = compileRegex(pattern, "extract.pattern")
                if (regex.captureCount != 2) throw captureGroups(pattern)
                CompiledOp.Extract(regex, nextSlot())
            }
            is Replace -> {
                val backtracking = compileBacktracking(pattern, "replace.pattern", limits)
                val regex = if (backtracking == null) compileRegex(pattern, "replace.pattern") else null
                if (backtracking?.canMatchEmpty ?: regex?.canMatchEmpty == true) throw invalidArgument("replace.pattern", pattern)
                val names = backtracking?.captureNames ?: regex?.captureNames.orEmpty()
                val pieces = replacement(with, names) ?: throw invalidArgument("replace.with", with)
                if (backtracking != null) {
                    CompiledOp.BacktrackReplace(backtracking, limits.steps, pieces)
                } else {
                    CompiledOp.Replace(regex!!, pieces)
                }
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
                val (year, zone) = defaults.compile()
                CompiledOp.Timestamp(TimeReader(compiled, year, zone))
            }
            is Classify -> {
                if (rules.isEmpty()) throw invalidArgument("classify.rules", "")
                val values = rules.map { it.second }
                val backtracking = rules.map { (pattern, _) -> compileBacktracking(pattern, "classify.pattern", limits) }
                val patterns =
                    rules.zip(backtracking) { (pattern, _), regex ->
                        if (regex == null) compileRegex(pattern, "classify.pattern") else null
                    }
                if (null in patterns) {
                    CompiledOp.BacktrackClassify(patterns, backtracking, limits.steps, values, default)
                } else {
                    CompiledOp.Classify(patterns.filterNotNull(), values, default)
                }
            }
            EmptyAsNone -> CompiledOp.EmptyAsNone
            is Custom -> CompiledOp.Custom(op)
        }
}

internal fun compileBacktracking(
    pattern: String,
    name: String,
    limits: BacktrackLimits,
): BacktrackRegex? =
    try {
        limits.compile(pattern)
    } catch (e: RegexSyntaxException) {
        throw SpecException.InvalidPattern(name, pattern, e.kind)
    }

internal fun compileRegex(
    pattern: String,
    name: String,
): RustRegex =
    try {
        RustRegex.compile(pattern)
    } catch (e: RegexSyntaxException) {
        throw SpecException.InvalidPattern(name, pattern, e.kind)
    }

private fun captureGroups(pattern: String): SpecException =
    SpecException.InvalidPattern("extract.pattern", pattern, PatternErrorKind.CAPTURE_GROUPS)

/** A piece of the replacement of `replace`: a [String], or the index of a capture group as an [Int]. */
private fun replacement(
    with: String,
    captureNames: List<String?>,
): List<Any>? {
    val pieces = ArrayList<Any>()
    val text = StringBuilder()
    var i = 0
    while (i < with.length) {
        val at = with.indexOf('$', i)
        if (at < 0) break
        text.append(with, i, at)
        if (with.startsWith("$$", at)) {
            text.append('$')
            i = at + 2
            continue
        }
        if (!with.startsWith("\${", at)) return null
        val end = with.indexOf('}', at + 2)
        if (end < 0) return null
        val name = with.substring(at + 2, end)
        val index =
            if (name.isNotEmpty() && name.all { it in '0'..'9' }) {
                name.toBigInteger().takeIf { it < captureNames.size.toBigInteger() }?.toInt() ?: return null
            } else {
                captureNames.indexOf(name).takeIf { it >= 0 } ?: return null
            }
        if (text.isNotEmpty()) {
            pieces.add(text.toString())
            text.setLength(0)
        }
        pieces.add(index)
        i = end + 1
    }
    text.append(with, i, with.length)
    if (text.isNotEmpty()) pieces.add(text.toString())
    return pieces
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
        scratch: MapScratch?,
    ): String?

    data object Trim : CompiledOp {
        override val name: String get() = "trim"

        override fun apply(
            text: String,
            context: Context,
            scratch: MapScratch?,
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
            scratch: MapScratch?,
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
            scratch: MapScratch?,
        ): String = text
    }

    class Extract(
        private val regex: RustRegex,
        private val slot: Int,
    ) : CompiledOp {
        override val name: String get() = "extract"

        fun matcher(): Matcher = regex.compiled.matcher("")

        override fun apply(
            text: String,
            context: Context,
            scratch: MapScratch?,
        ): String? {
            val matcher = scratch?.matchers?.getOrNull(slot)?.reset(text) ?: regex.compiled.matcher(text)
            return if (matcher.find()) matcher.group(1) else null
        }
    }

    class Replace(
        private val regex: RustRegex,
        private val with: List<Any>,
    ) : CompiledOp {
        override val name: String get() = "replace"

        override fun apply(
            text: String,
            context: Context,
            scratch: MapScratch?,
        ): String {
            val matcher = regex.compiled.matcher(text)
            if (!matcher.find()) return text
            val out = StringBuilder()
            var last = 0
            do {
                out.append(text, last, matcher.start())
                for (piece in with) {
                    if (piece is String) {
                        out.append(piece)
                    } else {
                        val group: String? = matcher.group(piece as Int)
                        if (group != null) out.append(group)
                    }
                }
                last = matcher.end()
            } while (matcher.find())
            return out.append(text, last, text.length).toString()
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
            scratch: MapScratch?,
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
            scratch: MapScratch?,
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
            scratch: MapScratch?,
        ): String? {
            val index = patterns.indexOfFirst { it.compiled.matcher(text).find() }
            return if (index >= 0) values[index] else default
        }
    }

    class BacktrackExtract(
        private val regex: BacktrackRegex,
        private val steps: Long,
    ) : CompiledOp {
        override val name: String get() = "extract"

        override fun apply(
            text: String,
            context: Context,
            scratch: MapScratch?,
        ): String? {
            val matcher = regex.matcher(text, steps)
            return if (matcher.find(0) == BacktrackMatcher.Result.MATCH) matcher.group(1) else null
        }
    }

    /** Gives no value when the matches together need more than `steps`. */
    class BacktrackReplace(
        private val regex: BacktrackRegex,
        private val steps: Long,
        private val with: List<Any>,
    ) : CompiledOp {
        override val name: String get() = "replace"

        override fun apply(
            text: String,
            context: Context,
            scratch: MapScratch?,
        ): String? {
            val matcher = regex.matcher(text, steps)
            val out = StringBuilder()
            var last = 0
            while (true) {
                when (matcher.find(last)) {
                    BacktrackMatcher.Result.MATCH -> {}
                    BacktrackMatcher.Result.NO_MATCH -> return out.append(text, last, text.length).toString()
                    BacktrackMatcher.Result.OUT_OF_STEPS -> return null
                }
                out.append(text, last, matcher.start(0))
                for (piece in with) out.append(piece as? String ?: matcher.group(piece as Int).orEmpty())
                last = matcher.end(0)
            }
        }
    }

    /**
     * A `classify` with a pattern that needs backtracking. Each rule has its
     * pattern in one of the two lists. Without steps left there is no value,
     * as the rule that runs out of them could have matched.
     */
    class BacktrackClassify(
        private val linear: List<RustRegex?>,
        private val backtracking: List<BacktrackRegex?>,
        private val steps: Long,
        private val values: List<String>,
        private val default: String?,
    ) : CompiledOp {
        override val name: String get() = "classify"

        override fun apply(
            text: String,
            context: Context,
            scratch: MapScratch?,
        ): String? {
            var left = steps
            for (i in values.indices) {
                val regex = backtracking[i]
                if (regex == null) {
                    if (linear[i]!!.compiled.matcher(text).find()) return values[i]
                    continue
                }
                val matcher = regex.matcher(text, left)
                when (matcher.find(0)) {
                    BacktrackMatcher.Result.MATCH -> return values[i]
                    BacktrackMatcher.Result.NO_MATCH -> left = matcher.steps
                    BacktrackMatcher.Result.OUT_OF_STEPS -> return null
                }
            }
            return default
        }
    }

    data object Lowercase : CompiledOp {
        override val name: String get() = "lowercase"

        override fun apply(
            text: String,
            context: Context,
            scratch: MapScratch?,
        ): String = Case.lowercase(text)
    }

    data object Uppercase : CompiledOp {
        override val name: String get() = "uppercase"

        override fun apply(
            text: String,
            context: Context,
            scratch: MapScratch?,
        ): String = Case.uppercase(text)
    }

    data object EmptyAsNone : CompiledOp {
        override val name: String get() = "empty_as_none"

        override fun apply(
            text: String,
            context: Context,
            scratch: MapScratch?,
        ): String? = text.ifEmpty { null }
    }

    class Custom(
        private val op: Op,
    ) : CompiledOp {
        override val name: String get() = op.name

        override fun apply(
            text: String,
            context: Context,
            scratch: MapScratch?,
        ): String? = op.apply(text)
    }
}

/** The items of a list field: the text split by the list op, or the text alone. */
internal fun items(
    text: String,
    listOp: CompiledOp?,
): List<String> = if (listOp is CompiledOp.SplitAll) text.split(listOp.separator) else listOf(text)
