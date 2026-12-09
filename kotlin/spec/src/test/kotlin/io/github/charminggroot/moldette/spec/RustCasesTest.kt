package io.github.charminggroot.moldette.spec

import io.github.charminggroot.moldette.core.Timestamp
import io.github.charminggroot.moldette.core.Value
import java.net.Inet6Address
import java.net.InetAddress
import kotlin.test.Test
import kotlin.test.assertTrue
import kotlin.test.fail

/**
 * Compares the JSON text of floats, timestamps, addresses and strings with
 * `moldette-spec`, as written by `rust/tools/reference-cases`.
 */
class RustCasesTest {
    @Test
    fun writesValuesAsTheRustSpecDoes() {
        val lines = javaClass.getResource("/reference-cases/spec.tsv")?.readText()?.lines()?.filter { it.isNotEmpty() } ?: error("cases")
        assertTrue(lines.size > 10_000, "cases were read")
        val failures = ArrayList<String>()
        for (line in lines) {
            val (kind, input, expected) = line.split('\t')
            val actual = JsonValue(value(kind, input)).toJson()
            if (actual != expected) failures.add("$kind $input: $actual, Rust $expected")
        }
        if (failures.isNotEmpty()) fail("${failures.size} differences:\n" + failures.take(50).joinToString("\n"))
    }

    private fun value(
        kind: String,
        input: String,
    ): Value =
        when (kind) {
            "float" -> Value.Float(Double.fromBits(java.lang.Long.parseUnsignedLong(input, 16)))
            "ts" -> {
                val (seconds, nanos, offset) = input.split(',')
                Value.Timestamp(Timestamp.of(seconds.toLong(), nanos.toInt(), offset.toInt()) ?: error(input))
            }
            "ip" -> {
                val (version, octets) = input.split(':')
                val bytes = bytes(octets)
                Value.Ip(if (version == "v4") InetAddress.getByAddress(bytes) else Inet6Address.getByAddress(null, bytes, null))
            }
            "str" -> Value.Str(String(bytes(input), Charsets.UTF_8))
            else -> error(kind)
        }

    private fun bytes(hex: String): ByteArray = ByteArray(hex.length / 2) { hex.substring(2 * it, 2 * it + 2).toInt(16).toByte() }
}
