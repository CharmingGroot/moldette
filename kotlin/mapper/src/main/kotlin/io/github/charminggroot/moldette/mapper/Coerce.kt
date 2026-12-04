package io.github.charminggroot.moldette.mapper

import io.github.charminggroot.moldette.core.Timestamp
import io.github.charminggroot.moldette.core.Type
import io.github.charminggroot.moldette.core.Value
import java.net.Inet6Address
import java.net.InetAddress

// Conversions as the Rust implementation performs them: `str::parse` for
// numbers and addresses, and RFC 3339 as the `time` crate reads it
// (`Timestamp.parseRfc3339`). The JVM parsers accept other text (non-ASCII
// digits, `0x1p3`, host names), so each grammar is checked here first.

private val INT = Regex("[+-]?[0-9]+")
private val FLOAT = Regex("[+-]?([0-9]+\\.?[0-9]*|\\.[0-9]+)([eE][+-]?[0-9]+)?")

internal fun coerce(
    text: String,
    type: Type,
): Value? =
    when (type) {
        Type.STRING -> Value.Str(text)
        Type.INT -> if (INT.matches(text)) text.toLongOrNull()?.let(Value::Int) else null
        Type.FLOAT ->
            if (FLOAT.matches(text)) text.toDouble().takeIf { it.isFinite() }?.let(Value::Float) else null
        Type.BOOL ->
            when (text) {
                "true" -> Value.Bool(true)
                "false" -> Value.Bool(false)
                else -> null
            }
        Type.TIMESTAMP -> Timestamp.parseRfc3339(text)?.let(Value::Timestamp)
        Type.IP -> IpAddress.parse(text)?.let(Value::Ip)
    }

/** `char::is_whitespace` of Rust: the White_Space property. */
internal fun isRustWhitespace(c: Int): Boolean =
    c in 0x09..0x0D || c == 0x20 || c == 0x85 || c == 0xA0 || c == 0x1680 || c in 0x2000..0x200A ||
        c == 0x2028 || c == 0x2029 || c == 0x202F || c == 0x205F || c == 0x3000

/** `str::trim` of Rust. */
internal fun rustTrim(text: String): String {
    var start = 0
    var end = text.length
    while (start < end) {
        val c = text.codePointAt(start)
        if (!isRustWhitespace(c)) break
        start += Character.charCount(c)
    }
    while (end > start) {
        val c = text.codePointBefore(end)
        if (!isRustWhitespace(c)) break
        end -= Character.charCount(c)
    }
    return text.substring(start, end)
}


/** `IpAddr::from_str` of Rust (`core::net::parser`). */
internal object IpAddress {
    fun parse(text: String): InetAddress? {
        val parser = Parser(text)
        val v4 = parser.atomically { parser.ipv4() }
        if (v4 != null) {
            return if (parser.atEnd()) InetAddress.getByAddress(v4) else null
        }
        val v6 = parser.atomically { parser.ipv6() } ?: return null
        if (!parser.atEnd()) return null
        return Inet6Address.getByAddress(null, v6, null)
    }

    private class Parser(
        private val text: String,
    ) {
        var pos = 0

        fun atEnd(): Boolean = pos == text.length

        fun <T> atomically(inner: () -> T?): T? {
            val start = pos
            val result = inner()
            if (result == null) pos = start
            return result
        }

        private fun readChar(c: Char): Boolean =
            atomically {
                if (pos < text.length && text[pos] == c) {
                    pos++
                    true
                } else {
                    null
                }
            } != null

        private fun digit(radix: Int): Int? {
            if (pos >= text.length || text[pos].code >= 0x80) return null
            val value = Character.digit(text[pos], radix)
            if (value < 0) return null
            pos++
            return value
        }

        private fun number(
            radix: Int,
            maxDigits: Int,
            allowZeroPrefix: Boolean,
            max: Int,
        ): Int? =
            atomically {
                var count = 0
                val leadingZero = pos < text.length && text[pos] == '0'
                var result = 0
                while (true) {
                    val d = digit(radix) ?: break
                    result = result * radix + d
                    count++
                    if (count > maxDigits) return@atomically null
                }
                when {
                    count == 0 -> null
                    !allowZeroPrefix && leadingZero && count > 1 -> null
                    result > max -> null
                    else -> result
                }
            }

        fun ipv4(): ByteArray? {
            val groups = ByteArray(4)
            for (i in 0..<4) {
                val group =
                    atomically {
                        if (i > 0 && !readChar('.')) null else number(10, 3, false, 255)
                    } ?: return null
                groups[i] = group.toByte()
            }
            return groups
        }

        /** Returns the number of groups read and whether the last two came from an IPv4 address. */
        private fun groups(
            out: IntArray,
            limit: Int,
        ): Pair<Int, Boolean> {
            for (i in 0..<limit) {
                if (i < limit - 1) {
                    val v4 = atomically { if (i > 0 && !readChar(':')) null else ipv4() }
                    if (v4 != null) {
                        out[i] = ((v4[0].toInt() and 0xFF) shl 8) or (v4[1].toInt() and 0xFF)
                        out[i + 1] = ((v4[2].toInt() and 0xFF) shl 8) or (v4[3].toInt() and 0xFF)
                        return (i + 2) to true
                    }
                }
                val group =
                    atomically { if (i > 0 && !readChar(':')) null else number(16, 4, true, 0xFFFF) }
                        ?: return i to false
                out[i] = group
            }
            return limit to false
        }

        fun ipv6(): ByteArray? {
            val head = IntArray(8)
            val (headSize, headIpv4) = groups(head, 8)
            if (headSize < 8) {
                if (headIpv4) return null
                if (!readChar(':') || !readChar(':')) return null
                val tail = IntArray(7)
                val (tailSize, _) = groups(tail, 8 - (headSize + 1))
                for (i in 0..<tailSize) head[8 - tailSize + i] = tail[i]
            }
            val bytes = ByteArray(16)
            for (i in 0..<8) {
                bytes[i * 2] = (head[i] shr 8).toByte()
                bytes[i * 2 + 1] = head[i].toByte()
            }
            return bytes
        }
    }
}
