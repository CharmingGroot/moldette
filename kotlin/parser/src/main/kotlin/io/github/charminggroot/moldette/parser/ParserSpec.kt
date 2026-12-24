package io.github.charminggroot.moldette.parser

import com.google.re2j.Matcher
import io.github.charminggroot.moldette.core.FieldRecord
import io.github.charminggroot.moldette.core.Malformed
import io.github.charminggroot.moldette.core.SpecException
import io.github.charminggroot.moldette.core.validateFieldNames
import io.github.charminggroot.moldette.regex.BacktrackLimits

/**
 * Reads named fields from raw records of one format. A body path names a
 * field whose text is read again with another spec, and the fields of that
 * spec follow those of this one.
 */
public class ParserSpec private constructor(
    private val format: Format,
    private val fields: List<Pair<String, String>>,
    private val paths: Paths,
    private val bodies: List<Pair<String, ParserSpec>>,
    private val emptyAsNone: Boolean,
    private val noneValues: List<String>,
    private val ignored: List<String>,
    private val columns: List<String>,
    /**
     * Whether the first record of an input is a header rather than a record
     * (#125). The caller, which splits the input, gives that record to
     * [checkHeader] instead of [parse].
     */
    public val hasHeader: Boolean,
    private val valueEnd: ValueEnd,
    private val limits: BacktrackLimits,
) {
    /**
     * Checks that the header `raw` starts with the names of `columns`, in
     * their order. Without `columns`, any header is accepted.
     */
    public fun checkHeader(raw: String): HeaderResult =
        try {
            HeaderResult.Ok((paths as? Paths.Delimited)?.columns?.checkHeader(raw).orEmpty())
        } catch (e: MalformedException) {
            HeaderResult.Malformed(Malformed(e.reason))
        }

    /** Reads one record, or tells why it does not match the format. */
    public fun parse(raw: String): ParseResult = parse(raw, null)

    /** The matcher and slots [parseWithScratch] reuses. Used by `Pipeline`; not part of the stable API (#223). */
    public fun scratch(): ParseScratch =
        (paths as? Paths.Regex)?.groups.let { ParseScratch(it?.matcher(), it?.slots()) }

    /**
     * Reads one record like [parse], reusing the matcher and slots of `scratch`, which
     * comes from [scratch] of this spec. Used by `Pipeline`; not part of the
     * stable API (#223).
     */
    public fun parseWithScratch(
        raw: String,
        scratch: ParseScratch,
    ): ParseResult = parse(raw, scratch)

    private fun parse(
        raw: String,
        scratch: ParseScratch?,
    ): ParseResult {
        val record = FieldRecord()
        return try {
            read(raw, record, scratch)
            ParseResult.Ok(record)
        } catch (e: MalformedException) {
            ParseResult.Malformed(Malformed(e.reason))
        }
    }

    private fun read(
        raw: String,
        record: FieldRecord,
        scratch: ParseScratch?,
    ) {
        val values = arrayOfNulls<String>(fields.size + bodies.size)
        val items = arrayOfNulls<MutableList<String>>(paths.listCount())
        paths.find(raw, values, items, scratch)
        emit(values, items, record)
    }

    private fun emit(
        values: Array<String?>,
        items: Array<MutableList<String>?>,
        record: FieldRecord,
    ) {
        for ((i, field) in fields.withIndex()) {
            val list = items.getOrNull(i)
            val value = values[i]?.takeUnless(::isNone)
            when {
                list != null -> record.insertList(field.first, list.filterNot(::isNone))
                value != null -> record.insert(field.first, value)
            }
        }
        for ((j, body) in bodies.withIndex()) {
            val text = values[fields.size + j]?.takeUnless(::isNone) ?: continue
            try {
                body.second.read(text, record, null)
            } catch (e: MalformedException) {
                malformed("body `${body.first}`: ${e.reason}")
            }
        }
    }

    private fun isNone(value: String): Boolean = (emptyAsNone && value.isEmpty()) || value in noneValues

    private fun collectNames(names: MutableList<String>) {
        fields.mapTo(names) { it.first }
        for ((_, spec) in bodies) spec.collectNames(names)
    }

    override fun equals(other: Any?): Boolean =
        other is ParserSpec &&
            format == other.format &&
            fields == other.fields &&
            bodies == other.bodies &&
            emptyAsNone == other.emptyAsNone &&
            noneValues == other.noneValues &&
            ignored == other.ignored &&
            columns == other.columns &&
            hasHeader == other.hasHeader &&
            valueEnd == other.valueEnd &&
            limits == other.limits

    override fun hashCode(): Int = 
        listOf(format, fields, bodies, emptyAsNone, noneValues, ignored, columns, hasHeader, valueEnd, limits).hashCode()

    override fun toString(): String = "ParserSpec(format=${format.name}, fields=$fields, bodies=${bodies.map { it.first }})"

    public class Builder internal constructor(
        private val format: Format,
    ) {
        private val fields = ArrayList<Pair<String, String>>()
        private val bodies = ArrayList<Pair<String, ParserSpec>>()
        private var emptyAsNone = false
        private var noneValues: List<String> = emptyList()
        private var ignored: List<String> = emptyList()
        private var columns: List<String> = emptyList()
        private var header = false
        private var valueEnd = ValueEnd.PAIR_DELIMITER
        private var limits = BacktrackLimits()

        public fun field(
            name: String,
            path: String,
        ): Builder = apply { fields.add(name to path) }

        /** Reads the text at `path` with `spec`; its fields follow the fields of this spec. */
        public fun body(
            path: String,
            spec: ParserSpec,
        ): Builder = apply { bodies.add(path to spec) }

        /** Leaves an empty text absent. */
        public fun emptyAsNone(): Builder = apply { emptyAsNone = true }

        /** Leaves a text equal to one of `values` absent (#100). */
        public fun noneValues(values: List<String>): Builder = apply { noneValues = values.toList() }

        /**
         * Names the paths of fields that are known but not read, for the
         * `json` and `kv` formats (#252). They are checked when the spec is
         * built and do not change what it reads.
         */
        public fun ignored(paths: List<String>): Builder = apply { ignored = paths.toList() }

        /**
         * Names the columns of a `delimited` record in their order, so that a
         * path is one of `names` instead of the number of a column (#125).
         */
        public fun columns(names: List<String>): Builder = apply { columns = names.toList() }

        /** Marks the first record of a `delimited` input as a header; see [ParserSpec.hasHeader]. */
        public fun header(): Builder = apply { header = true }

        /**
         * Sets where a value without quotes ends, for the `kv` format only.
         * The default is [ValueEnd.PAIR_DELIMITER].
         */
        public fun valueEnd(valueEnd: ValueEnd): Builder = apply { this.valueEnd = valueEnd }

        /**
         * Accepts a `regex` pattern with look-around, backreferences, atomic
         * groups or possessive repetitions, which may take `steps` steps on
         * one record; a record that needs more is malformed. 0, the default,
         * rejects such patterns (#196).
         */
        public fun backtrackSteps(steps: Long): Builder = apply { limits = limits.copy(steps = steps) }

        /**
         * Fails a pattern that needs backtracking and whose compiled form is
         * larger than `bytes`; 10 MiB by default. RE2/J has its own limits
         * for the other patterns.
         */
        public fun regexSizeLimit(bytes: Long): Builder = apply { limits = limits.copy(size = bytes) }

        /**
         * Fails on an empty or repeated field name across this spec and its
         * bodies, and on a path or argument that is not valid for the format.
         *
         * @throws SpecException
         */
        public fun build(): ParserSpec {
            val names = fields.mapTo(ArrayList()) { it.first }
            for ((_, spec) in bodies) spec.collectNames(names)
            validateFieldNames(names)
            val allPaths = fields.map { it.second } + bodies.map { it.first }
            if (format !is Format.Delimited) {
                if (columns.isNotEmpty()) throw SpecException.InvalidArgument("columns", columns.first())
                if (header) throw SpecException.InvalidArgument("header", "true")
            }
            if (valueEnd != ValueEnd.PAIR_DELIMITER && format !is Format.Kv) {
                throw SpecException.InvalidArgument("value_end", "next_key")
            }
            val paths = Paths.of(format, allPaths, columns, valueEnd, limits)
            if (paths is Paths.Json) {
                for (i in fields.size..<allPaths.size) {
                    if (paths.json.lists[i]) throw SpecException.InvalidPath(allPaths[i])
                }
            }
            if (ignored.isNotEmpty()) {
                if (format != Format.Json && format !is Format.Kv) throw SpecException.InvalidArgument("ignored", ignored.first())
                Paths.of(format, ignored)
            }
            return ParserSpec(
                format,
                fields.toList(),
                paths,
                bodies.toList(),
                emptyAsNone,
                noneValues,
                ignored,
                columns,
                header,
                valueEnd,
                limits,
            )
        }
    }

    public companion object {
        @JvmStatic
        public fun builder(format: Format): Builder = Builder(format)
    }
}

/** What [ParserSpec.checkHeader] found. */
public sealed interface HeaderResult {
    /** The header fits; `added` holds the columns after those the spec names. */
    public data class Ok(public val added: List<String>) : HeaderResult

    public data class Malformed(public val malformed: io.github.charminggroot.moldette.core.Malformed) : HeaderResult
}

/**
 * The matcher and slots that [ParserSpec.parseWithScratch] reuses from one record to the
 * next. Used by `Pipeline`; not part of the stable API (#223).
 */
public class ParseScratch internal constructor(
    internal val matcher: Matcher?,
    internal val slots: IntArray?,
)

private sealed interface Paths {
    fun find(
        raw: String,
        values: Array<String?>,
        items: Array<MutableList<String>?>,
        scratch: ParseScratch?,
    )

    fun listCount(): Int = 0

    class Json(
        val json: JsonPaths,
    ) : Paths {
        override fun find(
            raw: String,
            values: Array<String?>,
            items: Array<MutableList<String>?>,
            scratch: ParseScratch?,
        ) = json.find(raw, values, items)

        override fun listCount(): Int = if (true in json.lists) json.lists.size else 0
    }

    class Delimited(
        val columns: DelimitedColumns,
    ) : Paths {
        override fun find(
            raw: String,
            values: Array<String?>,
            items: Array<MutableList<String>?>,
            scratch: ParseScratch?,
        ) = columns.find(raw, values)
    }

    class Regex(
        val groups: RegexGroups,
    ) : Paths {
        override fun find(
            raw: String,
            values: Array<String?>,
            items: Array<MutableList<String>?>,
            scratch: ParseScratch?,
        ) = groups.find(raw, values, scratch?.matcher, scratch?.slots)
    }

    class Kv(
        val keys: KvKeys,
    ) : Paths {
        override fun find(
            raw: String,
            values: Array<String?>,
            items: Array<MutableList<String>?>,
            scratch: ParseScratch?,
        ) = keys.find(raw, values)
    }

    data object Text : Paths {
        override fun find(
            raw: String,
            values: Array<String?>,
            items: Array<MutableList<String>?>,
            scratch: ParseScratch?,
        ) = values.fill(withoutLineBreak(raw))
    }

    class Custom(
        val resolved: ResolvedCustom<*>,
    ) : Paths {
        override fun find(
            raw: String,
            values: Array<String?>,
            items: Array<MutableList<String>?>,
            scratch: ParseScratch?,
        ) = resolved.find(raw, values)
    }

    companion object {
        fun of(
            format: Format,
            paths: List<String>,
            columns: List<String> = emptyList(),
            valueEnd: ValueEnd = ValueEnd.PAIR_DELIMITER,
            limits: BacktrackLimits = BacktrackLimits(),
        ): Paths =
            when (format) {
                Format.Json -> Json(JsonPaths(paths))
                is Format.Delimited -> Delimited(DelimitedColumns(format.delimiter, paths, columns))
                is Format.Regex -> Regex(RegexGroups(format.pattern, paths, limits))
                is Format.Kv -> Kv(KvKeys(format.pairDelimiter, format.keyValueDelimiter, valueEnd, paths))
                Format.Text -> paths.find { it != "text" }?.let { throw SpecException.InvalidPath(it) } ?: Text
                is Format.Custom -> Custom(resolve(format.parser, paths))
            }

        private fun <P : Any> resolve(
            parser: Parser<P>,
            paths: List<String>,
        ): ResolvedCustom<P> = ResolvedCustom(parser, paths.map { parser.path(it) ?: throw SpecException.InvalidPath(it) })
    }
}

private class ResolvedCustom<P : Any>(
    private val parser: Parser<P>,
    private val paths: List<P>,
) {
    fun find(
        raw: String,
        values: Array<String?>,
    ) {
        val result = parser.read(withoutLineBreak(raw), paths, values)
        if (result != null) malformed(result.reason)
    }
}
