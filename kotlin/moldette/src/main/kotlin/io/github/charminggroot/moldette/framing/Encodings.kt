package io.github.charminggroot.moldette.framing

/**
 * The labels and single-byte tables of the WHATWG Encoding Standard, as the
 * Rust `encoding_rs` version in `encoding_rs.version` decodes them (#207).
 */
internal object Encodings {
    private val labels: Map<String, String> by lazy {
        resource("labels.tsv").associate { line -> line.substringBefore('\t') to line.substringAfter('\t') }
    }

    /** For each single-byte encoding, the code point of each byte, or -1 for a byte it does not decode. */
    val singleByte: Map<String, IntArray> by lazy {
        resource("single-byte.tsv").associate { line ->
            val points = line.substringAfter('\t').split(' ')
            line.substringBefore('\t') to IntArray(256) { if (points[it] == "-") -1 else points[it].toInt(16) }
        }
    }

    /** The name of the encoding of `label`, matched as the standard's "get an encoding" does. */
    fun forLabel(label: String): String? = labels[label.trim { it in ASCII_WHITESPACE }.lowercase(java.util.Locale.ROOT)]

    private fun resource(name: String): List<String> =
        (Encodings::class.java.getResourceAsStream(name) ?: error("$name is missing"))
            .bufferedReader()
            .use { reader -> reader.readLines().filter { it.isNotEmpty() } }

    private val ASCII_WHITESPACE = setOf('\t', '\n', '\u000C', '\r', ' ')
}

/** A decoder of the WHATWG Encoding Standard other than UTF-8. */
internal sealed class LegacyDecoder(
    val name: String,
) {
    /**
     * Calls `point` with each code point of `chunk`, or with -1 for each
     * invalid sequence, until `point` returns false. A sequence cut at the end
     * of the chunk is kept for the next one.
     */
    abstract fun decode(
        chunk: ByteArray,
        end: Boolean,
        point: (Int) -> Boolean,
    )
}

internal class SingleByteDecoder(
    name: String,
    private val table: IntArray,
) : LegacyDecoder(name) {
    override fun decode(
        chunk: ByteArray,
        end: Boolean,
        point: (Int) -> Boolean,
    ) {
        for (byte in chunk) {
            if (!point(table[byte.toInt() and 0xFF])) return
        }
    }
}

internal class Utf16Decoder(
    name: String,
    private val bigEndian: Boolean,
) : LegacyDecoder(name) {
    private var leadByte = -1
    private var leadSurrogate = -1

    override fun decode(
        chunk: ByteArray,
        end: Boolean,
        point: (Int) -> Boolean,
    ) {
        for (value in chunk) {
            val byte = value.toInt() and 0xFF
            if (leadByte < 0) {
                leadByte = byte
                continue
            }
            val unit = if (bigEndian) (leadByte shl 8) or byte else (byte shl 8) or leadByte
            leadByte = -1
            if (!decodeUnit(unit, point)) return
        }
        if (end && (leadByte >= 0 || leadSurrogate >= 0)) {
            leadByte = -1
            leadSurrogate = -1
            point(-1)
        }
    }

    private fun decodeUnit(
        unit: Int,
        point: (Int) -> Boolean,
    ): Boolean {
        if (leadSurrogate >= 0) {
            val lead = leadSurrogate
            leadSurrogate = -1
            if (unit in 0xDC00..0xDFFF) return point(0x10000 + ((lead - 0xD800) shl 10) + (unit - 0xDC00))
            if (!point(-1)) return false
        }
        return when (unit) {
            in 0xD800..0xDBFF -> {
                leadSurrogate = unit
                true
            }
            in 0xDC00..0xDFFF -> point(-1)
            else -> point(unit)
        }
    }
}
