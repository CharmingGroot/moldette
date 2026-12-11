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

    val jis0208: Index by lazy { Index(resource("jis0208.tsv")) }
    val jis0212: Index by lazy { Index(resource("jis0212.tsv")) }
    val eucKr: Index by lazy { Index(resource("euc-kr.tsv")) }
    val big5: Index by lazy { Index(resource("big5.tsv")) }
    val gb18030: Index by lazy { Index(resource("gb18030.tsv")) }

    /** The first pointer of each run of four-byte gb18030 pointers, and its code point or -1. */
    val gb18030Ranges: Pair<IntArray, IntArray> by lazy {
        val lines = resource("gb18030-ranges.tsv")
        IntArray(lines.size) { lines[it].substringBefore('\t').toInt() } to
            IntArray(lines.size) { lines[it].substringAfter('\t').let { point -> if (point == "-") -1 else point.toInt(16) } }
    }

    /** The name of the encoding of `label`, matched as the standard's "get an encoding" does. */
    fun forLabel(label: String): String? = labels[label.trim { it in ASCII_WHITESPACE }.lowercase(java.util.Locale.ROOT)]

    private fun resource(name: String): List<String> =
        (Encodings::class.java.getResourceAsStream(name) ?: error("$name is missing"))
            .bufferedReader()
            .use { reader -> reader.readLines().filter { it.isNotEmpty() } }

    private val ASCII_WHITESPACE = setOf('\t', '\n', '\u000C', '\r', ' ')
}

/** An index of the standard: the code points of each pointer that decodes. */
internal class Index(
    lines: List<String>,
) {
    private val first: IntArray
    private val second = HashMap<Int, Int>()

    init {
        val entries = lines.map { line -> line.substringBefore('\t').toInt() to line.substringAfter('\t').split(' ').map { it.toInt(16) } }
        first = IntArray(entries.maxOf { it.first } + 1) { -1 }
        for ((pointer, points) in entries) {
            first[pointer] = points[0]
            if (points.size > 1) second[pointer] = points[1]
        }
    }

    /** The first code point of `pointer`, or -1. */
    operator fun get(pointer: Int): Int = if (pointer in first.indices) first[pointer] else -1

    /** The second code point of `pointer`, or -1. */
    fun second(pointer: Int): Int = second[pointer] ?: -1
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

private const val END = -1
private const val CONTINUE = -2
private const val ERROR = -3
private const val FINISHED = -4

/**
 * A decoder written as the handler of the standard: it takes one byte, or
 * [END] at the end of the input, and returns a code point, [CONTINUE],
 * [ERROR] or [FINISHED]. Bytes it prepends are read again first.
 */
internal abstract class HandlerDecoder(
    name: String,
) : LegacyDecoder(name) {
    private val queue = ArrayDeque<Int>()

    /** A second code point of the last result, or -1. */
    protected var extra = -1

    protected abstract fun handle(byte: Int): Int

    protected fun prepend(vararg bytes: Int) {
        for (byte in bytes.reversed()) queue.addFirst(byte)
    }

    protected fun isAscii(byte: Int): Boolean = byte in 0x00..0x7F

    override fun decode(
        chunk: ByteArray,
        end: Boolean,
        point: (Int) -> Boolean,
    ) {
        var index = 0
        while (true) {
            val byte =
                when {
                    queue.isNotEmpty() -> queue.removeFirst()
                    index < chunk.size -> chunk[index++].toInt() and 0xFF
                    end -> END
                    else -> return
                }
            when (val result = handle(byte)) {
                CONTINUE -> {}
                FINISHED -> return
                ERROR -> if (!point(-1)) return
                else -> {
                    if (!point(result)) return
                    if (extra >= 0 && !point(extra.also { extra = -1 })) return
                }
            }
        }
    }
}

/** The decoder of gb18030, which GBK shares. */
internal class Gb18030Decoder(
    name: String,
) : HandlerDecoder(name) {
    private var first = 0
    private var second = 0
    private var third = 0

    override fun handle(byte: Int): Int {
        if (byte == END) {
            if (first == 0 && second == 0 && third == 0) return FINISHED
            first = 0
            second = 0
            third = 0
            return ERROR
        }
        if (third != 0) {
            if (byte !in 0x30..0x39) {
                prepend(second, third, byte)
                first = 0
                second = 0
                third = 0
                return ERROR
            }
            val point = rangesCodePoint((first - 0x81) * 12600 + (second - 0x30) * 1260 + (third - 0x81) * 10 + byte - 0x30)
            first = 0
            second = 0
            third = 0
            return if (point < 0) ERROR else point
        }
        if (second != 0) {
            if (byte in 0x81..0xFE) {
                third = byte
                return CONTINUE
            }
            prepend(second, byte)
            first = 0
            second = 0
            return ERROR
        }
        if (first != 0) {
            if (byte in 0x30..0x39) {
                second = byte
                return CONTINUE
            }
            val lead = first
            first = 0
            val offset = if (byte < 0x7F) 0x40 else 0x41
            val point = if (byte in 0x40..0x7E || byte in 0x80..0xFE) Encodings.gb18030[(lead - 0x81) * 190 + byte - offset] else -1
            if (point >= 0) return point
            if (isAscii(byte)) prepend(byte)
            return ERROR
        }
        return when {
            isAscii(byte) -> byte
            byte == 0x80 -> 0x20AC
            byte in 0x81..0xFE -> {
                first = byte
                CONTINUE
            }
            else -> ERROR
        }
    }

    private fun rangesCodePoint(pointer: Int): Int {
        if (pointer in 189000..1237575) return 0x10000 + pointer - 189000
        if (pointer > 39419) return -1
        val (starts, points) = Encodings.gb18030Ranges
        val run = starts.binarySearch(pointer).let { if (it >= 0) it else -it - 2 }
        return if (points[run] < 0) -1 else points[run] + pointer - starts[run]
    }
}

internal class Big5Decoder(
    name: String,
) : HandlerDecoder(name) {
    private var lead = 0

    override fun handle(byte: Int): Int {
        if (byte == END) {
            if (lead == 0) return FINISHED
            lead = 0
            return ERROR
        }
        if (lead != 0) {
            val first = lead
            lead = 0
            val offset = if (byte < 0x7F) 0x40 else 0x62
            val pointer = if (byte in 0x40..0x7E || byte in 0xA1..0xFE) (first - 0x81) * 157 + byte - offset else -1
            val point = if (pointer >= 0) Encodings.big5[pointer] else -1
            if (point >= 0) {
                extra = Encodings.big5.second(pointer)
                return point
            }
            if (isAscii(byte)) prepend(byte)
            return ERROR
        }
        return when {
            isAscii(byte) -> byte
            byte in 0x81..0xFE -> {
                lead = byte
                CONTINUE
            }
            else -> ERROR
        }
    }
}

internal class EucJpDecoder(
    name: String,
) : HandlerDecoder(name) {
    private var jis0212 = false
    private var lead = 0

    override fun handle(byte: Int): Int {
        if (byte == END) {
            if (lead == 0) return FINISHED
            lead = 0
            return ERROR
        }
        if (lead == 0x8E && byte in 0xA1..0xDF) {
            lead = 0
            return 0xFF61 - 0xA1 + byte
        }
        if (lead == 0x8F && byte in 0xA1..0xFE) {
            jis0212 = true
            lead = byte
            return CONTINUE
        }
        if (lead != 0) {
            val first = lead
            lead = 0
            val point =
                if (first in 0xA1..0xFE && byte in 0xA1..0xFE) {
                    (if (jis0212) Encodings.jis0212 else Encodings.jis0208)[(first - 0xA1) * 94 + byte - 0xA1]
                } else {
                    -1
                }
            jis0212 = false
            if (point >= 0) return point
            if (isAscii(byte)) prepend(byte)
            return ERROR
        }
        return when {
            isAscii(byte) -> byte
            byte == 0x8E || byte == 0x8F || byte in 0xA1..0xFE -> {
                lead = byte
                CONTINUE
            }
            else -> ERROR
        }
    }
}

internal class Iso2022JpDecoder(
    name: String,
) : HandlerDecoder(name) {
    private enum class State { ASCII, ROMAN, KATAKANA, LEAD_BYTE, TRAIL_BYTE, ESCAPE_START, ESCAPE }

    private var state = State.ASCII
    private var outputState = State.ASCII
    private var lead = 0
    private var output = false

    override fun handle(byte: Int): Int =
        when (state) {
            State.ASCII ->
                when {
                    byte == 0x1B -> escape()
                    byte in 0x00..0x7F && byte != 0x0E && byte != 0x0F -> text(byte)
                    byte == END -> FINISHED
                    else -> text(ERROR)
                }
            State.ROMAN ->
                when {
                    byte == 0x1B -> escape()
                    byte == 0x5C -> text(0xA5)
                    byte == 0x7E -> text(0x203E)
                    byte in 0x00..0x7F && byte != 0x0E && byte != 0x0F -> text(byte)
                    byte == END -> FINISHED
                    else -> text(ERROR)
                }
            State.KATAKANA ->
                when {
                    byte == 0x1B -> escape()
                    byte in 0x21..0x5F -> text(0xFF61 - 0x21 + byte)
                    byte == END -> FINISHED
                    else -> text(ERROR)
                }
            State.LEAD_BYTE ->
                when {
                    byte == 0x1B -> escape()
                    byte in 0x21..0x7E -> {
                        output = false
                        lead = byte
                        state = State.TRAIL_BYTE
                        CONTINUE
                    }
                    byte == END -> FINISHED
                    else -> text(ERROR)
                }
            State.TRAIL_BYTE ->
                when {
                    byte == 0x1B -> {
                        state = State.ESCAPE_START
                        ERROR
                    }
                    byte in 0x21..0x7E -> {
                        state = State.LEAD_BYTE
                        val point = Encodings.jis0208[(lead - 0x21) * 94 + byte - 0x21]
                        if (point < 0) ERROR else point
                    }
                    byte == END -> {
                        state = State.LEAD_BYTE
                        prepend(byte)
                        ERROR
                    }
                    else -> {
                        state = State.LEAD_BYTE
                        ERROR
                    }
                }
            State.ESCAPE_START ->
                if (byte == 0x24 || byte == 0x28) {
                    lead = byte
                    state = State.ESCAPE
                    CONTINUE
                } else {
                    prepend(byte)
                    output = false
                    state = outputState
                    ERROR
                }
            State.ESCAPE -> escapeSequence(byte)
        }

    private fun escape(): Int {
        state = State.ESCAPE_START
        return CONTINUE
    }

    private fun text(result: Int): Int {
        output = false
        return result
    }

    private fun escapeSequence(byte: Int): Int {
        val first = lead
        lead = 0
        val next =
            when {
                first == 0x28 && byte == 0x42 -> State.ASCII
                first == 0x28 && byte == 0x4A -> State.ROMAN
                first == 0x28 && byte == 0x49 -> State.KATAKANA
                first == 0x24 && (byte == 0x40 || byte == 0x42) -> State.LEAD_BYTE
                else -> null
            }
        if (next != null) {
            state = next
            outputState = next
            val wasOutput = output
            output = true
            return if (wasOutput) ERROR else CONTINUE
        }
        prepend(first, byte)
        output = false
        state = outputState
        return ERROR
    }
}

internal class ShiftJisDecoder(
    name: String,
) : HandlerDecoder(name) {
    private var lead = 0

    override fun handle(byte: Int): Int {
        if (byte == END) {
            if (lead == 0) return FINISHED
            lead = 0
            return ERROR
        }
        if (lead != 0) {
            val first = lead
            lead = 0
            val offset = if (byte < 0x7F) 0x40 else 0x41
            val leadOffset = if (first < 0xA0) 0x81 else 0xC1
            val pointer = if (byte in 0x40..0x7E || byte in 0x80..0xFC) (first - leadOffset) * 188 + byte - offset else -1
            if (pointer in 8836..10715) return 0xE000 - 8836 + pointer
            val point = if (pointer >= 0) Encodings.jis0208[pointer] else -1
            if (point >= 0) return point
            if (isAscii(byte)) prepend(byte)
            return ERROR
        }
        return when {
            isAscii(byte) || byte == 0x80 -> byte
            byte in 0xA1..0xDF -> 0xFF61 - 0xA1 + byte
            byte in 0x81..0x9F || byte in 0xE0..0xFC -> {
                lead = byte
                CONTINUE
            }
            else -> ERROR
        }
    }
}

internal class EucKrDecoder(
    name: String,
) : HandlerDecoder(name) {
    private var lead = 0

    override fun handle(byte: Int): Int {
        if (byte == END) {
            if (lead == 0) return FINISHED
            lead = 0
            return ERROR
        }
        if (lead != 0) {
            val first = lead
            lead = 0
            val point = if (byte in 0x41..0xFE) Encodings.eucKr[(first - 0x81) * 190 + byte - 0x41] else -1
            if (point >= 0) return point
            if (isAscii(byte)) prepend(byte)
            return ERROR
        }
        return when {
            isAscii(byte) -> byte
            byte in 0x81..0xFE -> {
                lead = byte
                CONTINUE
            }
            else -> ERROR
        }
    }
}
