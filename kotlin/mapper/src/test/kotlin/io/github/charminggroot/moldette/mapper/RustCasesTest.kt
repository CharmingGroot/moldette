package io.github.charminggroot.moldette.mapper

import io.github.charminggroot.moldette.core.Field
import io.github.charminggroot.moldette.core.FieldRecord
import io.github.charminggroot.moldette.core.OutputSchema
import io.github.charminggroot.moldette.core.SpecException
import io.github.charminggroot.moldette.core.Type
import io.github.charminggroot.moldette.core.Value
import java.net.Inet4Address
import kotlin.test.Test
import kotlin.test.assertTrue
import kotlin.test.fail

/**
 * Compares conversions, `trim`, `lowercase`, `uppercase`, `replace` and `template` with the Rust mapper, as written by
 * `rust/tools/reference-cases`.
 */
class RustCasesTest {
    private fun spec(
        type: Type,
        rule: Rule,
    ): MapperSpec = MapperSpec.builder(OutputSchema.builder("cases", 1).field(Field("v", type)).build()).rule(rule).build()

    private val specs =
        mapOf(
            "int" to spec(Type.INT, Rule("v", "v")),
            "float" to spec(Type.FLOAT, Rule("v", "v")),
            "bool" to spec(Type.BOOL, Rule("v", "v")),
            "timestamp" to spec(Type.TIMESTAMP, Rule("v", "v")),
            "ip" to spec(Type.IP, Rule("v", "v")),
            "string" to spec(Type.STRING, Rule("v", "v")),
            "trim" to spec(Type.STRING, Rule("v", "v").trim()),
            "lowercase" to spec(Type.STRING, Rule("v", "v").lowercase()),
            "uppercase" to spec(Type.STRING, Rule("v", "v").uppercase()),
        )

    @Test
    fun convertsAsTheRustMapperDoes() {
        val lines = javaClass.getResource("/reference-cases/mapper.tsv")?.readText()?.lines()?.filter { it.isNotEmpty() } ?: error("cases")
        assertTrue(lines.size > 150, "cases were read")
        val failures = ArrayList<String>()
        for (line in lines) {
            if (line.startsWith("template\t")) {
                templateCase(line.split('\t'))?.let(failures::add)
                continue
            }
            if (line.startsWith("replace\t")) {
                replaceCase(line.split('\t'))?.let(failures::add)
                continue
            }
            val (kind, text, expected) = line.split('\t')
            val input = unescape(text)
            val record = FieldRecord().apply { insert("v", input) }
            val actual = describe(specs.getValue(kind).map(record).get("v"))
            if (actual != expected) failures.add("$kind $text: $actual, Rust $expected")
        }
        if (failures.isNotEmpty()) fail("${failures.size} differences:\n" + failures.joinToString("\n"))
    }

    private fun templateCase(fields: List<String>): String? {
        val (_, template, record, expected) = fields
        val actual =
            try {
                val spec = spec(Type.STRING, Rule.template("v", unescape(template)))
                val input = FieldRecord()
                Regex("\"((?:[^\"\\\\]|\\\\.)*)\":(\"(?:[^\"\\\\]|\\\\.)*\")").findAll(record).forEach {
                    input.insert(unescape("\"" + it.groupValues[1] + "\""), unescape(it.groupValues[2]))
                }
                describe(spec.map(input).get("v"))
            } catch (e: SpecException.InvalidArgument) {
                "error argument ${e.name}"
            }
        return if (actual == expected) null else "template $template $record: $actual, Rust $expected"
    }

    private fun replaceCase(fields: List<String>): String? {
        val (_, pattern, with, text, expected) = fields
        val actual =
            try {
                val spec = spec(Type.STRING, Rule("v", "v").replace(unescape(pattern), unescape(with)))
                describe(spec.map(FieldRecord().apply { insert("v", unescape(text)) }).get("v"))
            } catch (e: SpecException.InvalidArgument) {
                "error argument ${e.name}"
            } catch (e: SpecException.InvalidPattern) {
                "error pattern ${e.name} ${e.kind.name.lowercase()}"
            }
        return if (actual == expected) null else "replace $pattern $with $text: $actual, Rust $expected"
    }

    private fun describe(value: Value?): String =
        when (value) {
            null -> "none"
            is Value.Str -> "str:" + escape(value.value)
            is Value.Int -> "int:${value.value}"
            is Value.Float -> "float:%016x".format(value.value.toRawBits())
            is Value.Bool -> "bool:${value.value}"
            is Value.Timestamp -> "ts:${value.value.seconds},${value.value.nanos},${value.value.offsetSeconds}"
            is Value.Ip -> {
                val version = if (value.value is Inet4Address) "v4" else "v6"
                "ip:$version:" + value.value.address.joinToString("") { "%02x".format(it) }
            }
            is Value.List -> error("list")
        }

    /** Writes a string as serde_json does. */
    private fun escape(text: String): String {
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
                'r' -> out.append('\r')
                't' -> out.append('\t')
                'b' -> out.append('\b')
                'f' -> out.append('\u000C')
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
