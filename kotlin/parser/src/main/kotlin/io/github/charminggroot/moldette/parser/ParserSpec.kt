package io.github.charminggroot.moldette.parser

import io.github.charminggroot.moldette.core.FieldRecord
import io.github.charminggroot.moldette.core.Malformed
import io.github.charminggroot.moldette.core.SpecException
import io.github.charminggroot.moldette.core.validateFieldNames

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
) {
    /** Reads one record, or tells why it does not match the format. */
    public fun parse(raw: String): ParseResult {
        val record = FieldRecord()
        return try {
            read(raw, record)
            ParseResult.Ok(record)
        } catch (e: MalformedException) {
            ParseResult.Malformed(Malformed(e.reason))
        }
    }

    private fun read(
        raw: String,
        record: FieldRecord,
    ) {
        val values = arrayOfNulls<String>(fields.size + bodies.size)
        val items = arrayOfNulls<MutableList<String>>(paths.listCount())
        paths.find(raw, values, items)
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
                body.second.read(text, record)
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
            noneValues == other.noneValues

    override fun hashCode(): Int = listOf(format, fields, bodies, emptyAsNone, noneValues).hashCode()

    override fun toString(): String = "ParserSpec(format=${format.name}, fields=$fields, bodies=${bodies.map { it.first }})"

    public class Builder internal constructor(
        private val format: Format,
    ) {
        private val fields = ArrayList<Pair<String, String>>()
        private val bodies = ArrayList<Pair<String, ParserSpec>>()
        private var emptyAsNone = false
        private var noneValues: List<String> = emptyList()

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
            val paths = Paths.of(format, allPaths)
            if (paths is Paths.Json) {
                for (i in fields.size..<allPaths.size) {
                    if (paths.json.lists[i]) throw SpecException.InvalidPath(allPaths[i])
                }
            }
            return ParserSpec(format, fields.toList(), paths, bodies.toList(), emptyAsNone, noneValues)
        }
    }

    public companion object {
        @JvmStatic
        public fun builder(format: Format): Builder = Builder(format)
    }
}

private sealed interface Paths {
    fun find(
        raw: String,
        values: Array<String?>,
        items: Array<MutableList<String>?>,
    )

    fun listCount(): Int = 0

    class Json(
        val json: JsonPaths,
    ) : Paths {
        override fun find(
            raw: String,
            values: Array<String?>,
            items: Array<MutableList<String>?>,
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
        ) = columns.find(raw, values)
    }

    class Regex(
        val groups: RegexGroups,
    ) : Paths {
        override fun find(
            raw: String,
            values: Array<String?>,
            items: Array<MutableList<String>?>,
        ) = groups.find(raw, values)
    }

    class Kv(
        val keys: KvKeys,
    ) : Paths {
        override fun find(
            raw: String,
            values: Array<String?>,
            items: Array<MutableList<String>?>,
        ) = keys.find(raw, values)
    }

    class Custom(
        val resolved: ResolvedCustom<*>,
    ) : Paths {
        override fun find(
            raw: String,
            values: Array<String?>,
            items: Array<MutableList<String>?>,
        ) = resolved.find(raw, values)
    }

    companion object {
        fun of(
            format: Format,
            paths: List<String>,
        ): Paths =
            when (format) {
                Format.Json -> Json(JsonPaths(paths))
                is Format.Delimited -> Delimited(DelimitedColumns(format.delimiter, paths))
                is Format.Regex -> Regex(RegexGroups(format.pattern, paths))
                is Format.Kv -> Kv(KvKeys(format.pairDelimiter, format.keyValueDelimiter, paths))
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
