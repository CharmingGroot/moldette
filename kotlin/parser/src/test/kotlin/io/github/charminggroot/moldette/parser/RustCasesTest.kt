package io.github.charminggroot.moldette.parser

import io.github.charminggroot.moldette.core.FieldRecord
import io.github.charminggroot.moldette.core.SpecException
import kotlin.test.Test
import kotlin.test.assertTrue
import kotlin.test.fail

/** Compares specs and records with the Rust parser, as written by `rust/tools/reference-cases`. */
class RustCasesTest {
    /**
     * Records jackson-core rejects and serde_json reads: jackson checks the
     * escapes of every object key, serde_json only those of the keys it reads.
     */
    private val knownDifferences = setOf("{\"skip\":{\"\\ud800\":1},\"id\":\"A\"}")

    @Test
    fun readsRecordsAsTheRustParserDoes() {
        val lines = javaClass.getResource("/reference-cases/parser.tsv")?.readText()?.lines()?.filter { it.isNotEmpty() } ?: error("cases")
        assertTrue(lines.size > 100, "cases were read")
        val failures = ArrayList<String>()
        var parser: ParserSpec? = null
        var names = emptyList<String>()
        for (line in lines) {
            val fields = line.split('\t')
            when (fields[0]) {
                "S" -> {
                    @Suppress("UNCHECKED_CAST")
                    val spec = MiniJson(fields[1]).value() as Map<String, Any?>
                    parser =
                        try {
                            build(spec)
                        } catch (e: SpecException) {
                            null
                        }
                    names = names(spec)
                    val actual = if (parser != null) "ok" else "error"
                    if (actual != fields[2]) failures.add("spec ${fields[1]}: $actual, Rust ${fields[2]}")
                }
                "R" -> {
                    val raw = MiniJson(fields[1]).value() as String
                    val actual =
                        when (val result = parser!!.parse(raw)) {
                            is ParseResult.Malformed -> "malformed"
                            is ParseResult.Ok -> describe(result.record, names)
                        }
                    when {
                        raw in knownDifferences -> if (actual != "malformed") failures.add("${fields[1]}: no longer differs")
                        actual != fields[2] -> failures.add("${fields[1]}: $actual, Rust ${fields[2]}")
                    }
                }
            }
        }
        if (failures.isNotEmpty()) fail("${failures.size} differences:\n" + failures.joinToString("\n"))
    }

    @Suppress("UNCHECKED_CAST")
    private fun build(spec: Map<String, Any?>): ParserSpec {
        fun text(key: String) = spec[key] as String? ?: ""
        fun codePoint(key: String) = text(key).codePointAt(0)
        val format =
            when (spec["format"]) {
                "json" -> Format.Json
                "delimited" -> Format.Delimited(codePoint("delimiter"))
                "kv" -> Format.Kv(codePoint("pair"), codePoint("kv"))
                "text" -> Format.Text
                else -> Format.Regex(text("pattern"))
            }
        var builder = ParserSpec.builder(format)
        for (field in spec["fields"] as List<List<String>>? ?: emptyList()) builder = builder.field(field[0], field[1])
        for (body in spec["bodies"] as List<List<Any?>>? ?: emptyList()) {
            builder = builder.body(body[0] as String, build(body[1] as Map<String, Any?>))
        }
        if (spec["empty_as_none"] == true) builder = builder.emptyAsNone()
        (spec["none_values"] as List<String>?)?.let { builder = builder.noneValues(it) }
        if (spec["value_end"] == "next_key") builder = builder.valueEnd(ValueEnd.NEXT_KEY)
        return builder.build()
    }

    @Suppress("UNCHECKED_CAST")
    private fun names(spec: Map<String, Any?>): List<String> =
        (spec["fields"] as List<List<String>>? ?: emptyList()).map { it[0] } +
            (spec["bodies"] as List<List<Any?>>? ?: emptyList()).flatMap { names(it[1] as Map<String, Any?>) }

    private fun describe(
        record: FieldRecord,
        names: List<String>,
    ): String {
        val texts = record.fields.joinToString(",") { (n, v) -> "[${quote(n)},${quote(v)}]" }
        val lists = names.mapNotNull { name -> record.getList(name)?.let { items -> "[${quote(name)},[${items.joinToString(",") { quote(it) }}]]" } }
        return "{\"lists\":[${lists.joinToString(",")}],\"texts\":[$texts]}"
    }

    /** A string as serde_json writes it. */
    private fun quote(text: String): String {
        val out = StringBuilder("\"")
        for (c in text) {
            when {
                c == '"' -> out.append("\\\"")
                c == '\\' -> out.append("\\\\")
                c == '\n' -> out.append("\\n")
                c == '\r' -> out.append("\\r")
                c == '\t' -> out.append("\\t")
                c == '\b' -> out.append("\\b")
                c == '\u000C' -> out.append("\\f")
                c.code < 0x20 -> out.append("\\u%04x".format(c.code))
                else -> out.append(c)
            }
        }
        return out.append('"').toString()
    }
}

/** Reads the JSON the case file holds: objects, arrays, strings, booleans and null. */
internal class MiniJson(
    private val text: String,
) {
    private var pos = 0

    fun value(): Any? {
        skip()
        return when (text[pos]) {
            '{' -> obj()
            '[' -> arr()
            '"' -> str()
            't' -> literal("true", true)
            'f' -> literal("false", false)
            'n' -> literal("null", null)
            else -> error("value at $pos")
        }
    }

    private fun skip() {
        while (pos < text.length && text[pos].isWhitespace()) pos++
    }

    private fun literal(
        word: String,
        value: Any?,
    ): Any? {
        pos += word.length
        return value
    }

    private fun obj(): Map<String, Any?> {
        val out = LinkedHashMap<String, Any?>()
        pos++
        skip()
        if (text[pos] == '}') return out.also { pos++ }
        while (true) {
            skip()
            val key = str()
            skip()
            pos++
            out[key] = value()
            skip()
            if (text[pos++] == '}') return out
        }
    }

    private fun arr(): List<Any?> {
        val out = ArrayList<Any?>()
        pos++
        skip()
        if (text[pos] == ']') return out.also { pos++ }
        while (true) {
            out.add(value())
            skip()
            if (text[pos++] == ']') return out
        }
    }

    private fun str(): String {
        val out = StringBuilder()
        pos++
        while (text[pos] != '"') {
            val c = text[pos++]
            if (c != '\\') {
                out.append(c)
                continue
            }
            when (val e = text[pos++]) {
                'n' -> out.append('\n')
                'r' -> out.append('\r')
                't' -> out.append('\t')
                'b' -> out.append('\b')
                'f' -> out.append('\u000C')
                'u' -> {
                    out.append(text.substring(pos, pos + 4).toInt(16).toChar())
                    pos += 4
                }
                else -> out.append(e)
            }
        }
        pos++
        return out.toString()
    }
}
