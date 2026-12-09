package io.github.charminggroot.moldette.mapper

import io.github.charminggroot.moldette.core.Context
import io.github.charminggroot.moldette.core.Field
import io.github.charminggroot.moldette.core.FieldRecord
import io.github.charminggroot.moldette.core.OutputSchema
import io.github.charminggroot.moldette.core.SpecException
import io.github.charminggroot.moldette.core.Timestamp
import io.github.charminggroot.moldette.core.Type
import io.github.charminggroot.moldette.core.Value
import kotlin.test.Test
import kotlin.test.assertTrue
import kotlin.test.fail

/**
 * Compares format descriptions and the `timestamp` op with the Rust mapper,
 * as written by `rust/tools/reference-cases`.
 */
class RustTimestampCasesTest {
    private fun schema(type: Type): OutputSchema = OutputSchema.builder("cases", 1).field(Field("t", type)).build()

    @Test
    fun readsTimesAsTheRustMapperDoes() {
        val lines = javaClass.getResource("/reference-cases/timestamp.tsv")?.readText()?.lines()?.filter { it.isNotEmpty() } ?: error("cases")
        assertTrue(lines.size > 150, "cases were read")
        val failures = ArrayList<String>()
        for (line in lines) {
            val fields = line.split('\t')
            when (fields[0]) {
                "F" -> {
                    val format = unescape(fields[1])
                    val ok =
                        try {
                            MapperSpec.builder(schema(Type.TIMESTAMP)).rule(Rule("t", "v").timestamp(listOf(format))).build()
                            true
                        } catch (e: SpecException.InvalidArgument) {
                            false
                        }
                    val actual = if (ok) "ok" else "error"
                    if (actual != fields[2]) failures.add("format ${fields[1]}: $actual, Rust ${fields[2]}")
                }
                "T" -> {
                    val formats = Regex("\"((?:[^\"\\\\]|\\\\.)*)\"").findAll(fields[1]).map { unescape(it.value) }.toList()
                    var defaults = TimestampDefaults()
                    if (fields[2] != "-") defaults = defaults.year(fields[2].toInt())
                    if (fields[3] != "-") defaults = defaults.offset(fields[3])
                    val context = if (fields[4] == "-") Context() else Context.withReference(Timestamp.of(fields[4].toLong(), 0, 0)!!)
                    val record = FieldRecord().apply { insert("v", unescape(fields[5])) }
                    val typed = MapperSpec.builder(schema(Type.TIMESTAMP)).rule(Rule("t", "v").timestampWith(formats, defaults)).build()
                    val written = MapperSpec.builder(schema(Type.STRING)).rule(Rule("t", "v").timestampWith(formats, defaults)).build()
                    val value =
                        when (val v = typed.mapWith(record, context).get("t")) {
                            null -> "none"
                            is Value.Timestamp -> "ts:${v.value.seconds},${v.value.nanos},${v.value.offsetSeconds}"
                            else -> "unexpected $v"
                        }
                    val text =
                        when (val v = written.mapWith(record, context).get("t")) {
                            null -> "none"
                            is Value.Str -> "str:\"${v.value}\""
                            else -> "unexpected $v"
                        }
                    if (value != fields[6] || text != fields[7]) {
                        failures.add("${fields[1]} on ${fields[5]}: $value $text, Rust ${fields[6]} ${fields[7]}")
                    }
                }
                else -> error("line $line")
            }
        }
        if (failures.isNotEmpty()) fail("${failures.size} differences:\n" + failures.joinToString("\n"))
    }

    private fun unescape(json: String): String {
        val out = StringBuilder()
        var i = 1
        while (i < json.length - 1) {
            val c = json[i++]
            if (c != '\\') {
                out.append(c)
                continue
            }
            when (val e = json[i++]) {
                'n' -> out.append('\n')
                't' -> out.append('\t')
                'u' -> {
                    out.append(json.substring(i, i + 4).toInt(16).toChar())
                    i += 4
                }
                else -> out.append(e)
            }
        }
        return out.toString()
    }
}
