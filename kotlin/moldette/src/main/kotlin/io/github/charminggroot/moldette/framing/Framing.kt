package io.github.charminggroot.moldette.framing

import io.github.charminggroot.moldette.core.SpecException
import io.github.charminggroot.moldette.regex.RegexSyntaxException
import io.github.charminggroot.moldette.regex.RustRegex
import java.nio.ByteBuffer
import java.nio.ByteOrder
import java.util.function.Consumer

/** What a [Framer] does with bytes that its encoding cannot decode (#195). */
public enum class InvalidBytes {
    /** Stops with [FrameErrorKind.InvalidUtf8] or [FrameErrorKind.InvalidEncoding]. */
    ERROR,

    /** Replaces each invalid sequence with U+FFFD. */
    REPLACE,
}

/**
 * How an input stream is decoded and split into raw records (#103). A [Framer]
 * built from it splits one stream. A builder is immutable and can be shared
 * between threads.
 */
public class FramerBuilder private constructor(
    private val split: Split,
    private val maxLen: Int,
    private val invalidBytes: InvalidBytes,
    private val encoding: String?,
) {
    /** Fails a record longer than `len` bytes of UTF-8 text instead of buffering it. */
    public fun maxRecordLen(len: Int): FramerBuilder = FramerBuilder(split, len, invalidBytes, encoding)

    /** Sets what happens to bytes that the encoding cannot decode; the default is [InvalidBytes.ERROR]. */
    public fun invalidBytes(invalidBytes: InvalidBytes): FramerBuilder = FramerBuilder(split, maxLen, invalidBytes, encoding)

    /**
     * Decodes the input in the encoding of `label`, a label of the WHATWG
     * Encoding Standard, instead of UTF-8 (#207). The build fails for a label
     * of no encoding and for the labels of the `replacement` encoding.
     *
     * @throws SpecException
     */
    public fun encoding(label: String): FramerBuilder {
        val name =
            Encodings.forLabel(label)?.takeIf { it != "replacement" }
                ?: throw SpecException.InvalidArgument("encoding", label)
        return FramerBuilder(split, maxLen, invalidBytes, name.takeIf { it != "UTF-8" })
    }

    /** A framer at the start of a new stream. */
    public fun build(): Framer {
        val mode =
            when (split) {
                Split.Lines -> Mode.Lines
                is Split.Multiline -> Mode.Multiline(split.start)
                Split.Json -> Mode.Json(JsonScanner())
            }
        val decoder =
            when (encoding) {
                null -> null
                "UTF-16LE" -> Utf16Decoder(encoding, bigEndian = false)
                "UTF-16BE" -> Utf16Decoder(encoding, bigEndian = true)
                "GBK", "gb18030" -> Gb18030Decoder(encoding)
                "Big5" -> Big5Decoder(encoding)
                "EUC-JP" -> EucJpDecoder(encoding)
                "ISO-2022-JP" -> Iso2022JpDecoder(encoding)
                "Shift_JIS" -> ShiftJisDecoder(encoding)
                "EUC-KR" -> EucKrDecoder(encoding)
                else -> SingleByteDecoder(encoding, Encodings.singleByte.getValue(encoding))
            }
        return Framer(mode, maxLen, invalidBytes, decoder)
    }

    public companion object {
        /** The default of [maxRecordLen]. */
        public const val DEFAULT_MAX_RECORD_LEN: Int = 16 shl 20

        /** One record per line, without its `\n` or `\r\n`. */
        @JvmStatic
        public fun lines(): FramerBuilder = FramerBuilder(Split.Lines, DEFAULT_MAX_RECORD_LEN, InvalidBytes.ERROR, null)

        /**
         * A record starts at a line matching `start`, and each following line
         * that does not match is appended to it after a `\n`. Lines before the
         * first match start a record of their own. The build fails when `start`
         * is not a valid regular expression.
         *
         * @throws SpecException
         */
        @JvmStatic
        public fun multiline(start: String): FramerBuilder {
            val regex =
                try {
                    RustRegex.compile(start)
                } catch (e: RegexSyntaxException) {
                    throw SpecException.InvalidPattern("record_start", start, e.kind)
                }
            return FramerBuilder(Split.Multiline(regex), DEFAULT_MAX_RECORD_LEN, InvalidBytes.ERROR, null)
        }

        /**
         * One record per JSON value, the values separated by whitespace, or one
         * record per element when the input is a single top-level array. Only the
         * boundaries of values are found; their content is left to the parser.
         */
        @JvmStatic
        public fun json(): FramerBuilder = FramerBuilder(Split.Json, DEFAULT_MAX_RECORD_LEN, InvalidBytes.ERROR, null)
    }
}

private sealed interface Split {
    data object Lines : Split

    class Multiline(
        val start: RustRegex,
    ) : Split

    data object Json : Split
}

/**
 * Splits one input stream, fed in chunks of bytes, into raw records.
 *
 * The input is decoded before it is split, and a byte order mark of its
 * encoding at its start is dropped (#195). A chunk may end anywhere, even
 * inside an encoded character. After an error the framer stops and throws that
 * error again. A framer keeps the state of one stream and is not shared between
 * threads.
 */
public class Framer internal constructor(
    private val mode: Mode,
    private val maxLen: Int,
    private val invalidBytes: InvalidBytes,
    private val legacy: LegacyDecoder?,
) {
    private val incomplete = Bytes()
    private val decoded = Bytes()
    private var started = false
    private val pending = Bytes()
    private var emitted = 0L
    private var error: FrameException? = null

    /** The number of invalid sequences replaced so far, with [InvalidBytes.REPLACE]. */
    public var replacements: Long = 0
        private set

    /**
     * Frames `chunk`, calling `emit` with each record completed by it.
     *
     * @throws FrameException
     */
    public fun push(
        chunk: ByteArray,
        emit: Consumer<String>,
    ) {
        run { decodeAndFrame(chunk, false, emit) }
    }

    /**
     * Frames what remains at the end of the input.
     *
     * @throws FrameException
     */
    public fun finish(emit: Consumer<String>) {
        run { decodeAndFrame(ByteArray(0), true, emit) }
    }

    /** Splits the text decoded before an invalid sequence, then reports it. */
    private fun decodeAndFrame(
        chunk: ByteArray,
        end: Boolean,
        emit: Consumer<String>,
    ) {
        val failure = decode(chunk, end)
        frame(end && failure == null, emit)
        failure?.let { throw Failure(it) }
    }

    /**
     * Appends the text of `chunk` to the pending bytes, keeping a sequence cut
     * at the end of the chunk for the next one.
     */
    private fun decode(
        chunk: ByteArray,
        end: Boolean,
    ): FrameErrorKind? {
        val legacy = legacy ?: return decodeUtf8(chunk, end)
        decoded.length = 0
        var failure: FrameErrorKind? = null
        legacy.decode(chunk, end) { point ->
            when {
                point >= 0 -> decoded.appendCodePoint(point)
                invalidBytes == InvalidBytes.ERROR -> failure = FrameErrorKind.InvalidEncoding(legacy.name)
                else -> {
                    decoded.appendCodePoint(0xFFFD)
                    replacements++
                }
            }
            failure == null
        }
        appendText(decoded.array, 0, decoded.length)
        return failure
    }

    private fun decodeUtf8(
        chunk: ByteArray,
        end: Boolean,
    ): FrameErrorKind? {
        val bytes =
            if (incomplete.length == 0) {
                chunk
            } else {
                incomplete.append(chunk)
                incomplete.array.copyOf(incomplete.length).also { incomplete.clear() }
            }
        val words = ByteBuffer.wrap(bytes).order(ByteOrder.LITTLE_ENDIAN)
        var from = 0
        var index = 0
        while (index < bytes.size) {
            if (index + 8 <= bytes.size) {
                val high = words.getLong(index) and NON_ASCII
                if (high == 0L) {
                    index += 8
                    continue
                }
                index += java.lang.Long.numberOfTrailingZeros(high) ushr 3
            } else if (bytes[index] >= 0) {
                index++
                continue
            }
            val length = sequenceLength(bytes, index)
            if (length > 0) {
                index += length
                continue
            }
            appendText(bytes, from, index)
            if (length == CUT && !end) {
                incomplete.append(bytes, index, bytes.size)
                return null
            }
            if (invalidBytes == InvalidBytes.ERROR) return FrameErrorKind.InvalidUtf8
            appendText(REPLACEMENT, 0, REPLACEMENT.size)
            replacements++
            index = if (length == CUT) bytes.size else index - length
            from = index
        }
        appendText(bytes, from, bytes.size)
        return null
    }

    private fun appendText(
        bytes: ByteArray,
        from: Int,
        to: Int,
    ) {
        if (started || from == to) {
            pending.append(bytes, from, to)
            return
        }
        started = true
        val bom = to - from >= 3 && (0 until 3).all { bytes[from + it] == BOM[it] }
        pending.append(bytes, if (bom) from + 3 else from, to)
    }

    private fun run(step: () -> Unit) {
        error?.let { throw it }
        try {
            step()
        } catch (failure: Failure) {
            val error = FrameException(failure.kind, emitted + 1)
            pending.clear()
            this.error = error
            throw error
        }
    }

    private fun frame(
        end: Boolean,
        emit: Consumer<String>,
    ) {
        when (val mode = mode) {
            Mode.Lines -> {
                val consumed = frameLines(pending, end, maxLen) { from, to -> emitRecord(pending.array, from, to, emit) }
                pending.drop(consumed)
            }
            is Mode.Multiline -> {
                val consumed =
                    frameLines(pending, end, maxLen) { from, to ->
                        val text = String(pending.array, from, to - from, Charsets.UTF_8)
                        val current = mode.current
                        if (current != null && !mode.start.compiled.matcher(text).find()) {
                            if (current.length + 1 + (to - from) > maxLen) throw Failure(FrameErrorKind.TooLong(maxLen))
                            current.append(byteArrayOf('\n'.code.toByte()))
                            current.append(pending.array, from, to)
                        } else {
                            mode.current = Bytes().apply { append(pending.array, from, to) }
                            current?.let { emitRecord(it.array, 0, it.length, emit) }
                        }
                    }
                pending.drop(consumed)
                if (end) {
                    mode.current?.let { emitRecord(it.array, 0, it.length, emit) }
                    mode.current = null
                }
            }
            is Mode.Json -> {
                val consumed = mode.scanner.scan(pending, end, maxLen) { from, to -> emitRecord(pending.array, from, to, emit) }
                pending.drop(consumed)
            }
        }
    }

    private fun emitRecord(
        bytes: ByteArray,
        from: Int,
        to: Int,
        emit: Consumer<String>,
    ) {
        emit.accept(String(bytes, from, to - from, Charsets.UTF_8))
        emitted++
    }
}

private val REPLACEMENT = "\uFFFD".toByteArray()
private val BOM = "\uFEFF".toByteArray()
private const val CUT = Int.MIN_VALUE
private const val NON_ASCII = -0x7F7F7F7F7F7F7F80L

/**
 * The length of the UTF-8 sequence at `index` when it is valid, the negated
 * length of its maximal invalid subpart, or [CUT] when the input ends inside it.
 */
private fun sequenceLength(
    bytes: ByteArray,
    index: Int,
): Int {
    val lead = bytes[index].toInt() and 0xFF
    if (lead < 0x80) return 1
    val continuations: Int
    var low = 0x80
    var high = 0xBF
    when (lead) {
        in 0xC2..0xDF -> continuations = 1
        0xE0 -> {
            continuations = 2
            low = 0xA0
        }
        0xED -> {
            continuations = 2
            high = 0x9F
        }
        in 0xE1..0xEF -> continuations = 2
        0xF0 -> {
            continuations = 3
            low = 0x90
        }
        0xF4 -> {
            continuations = 3
            high = 0x8F
        }
        in 0xF1..0xF3 -> continuations = 3
        else -> return -1
    }
    for (offset in 1..continuations) {
        if (index + offset == bytes.size) return CUT
        val byte = bytes[index + offset].toInt() and 0xFF
        if (byte !in low..high) return -offset
        low = 0x80
        high = 0xBF
    }
    return continuations + 1
}

internal sealed interface Mode {
    data object Lines : Mode

    class Multiline(
        val start: RustRegex,
    ) : Mode {
        var current: Bytes? = null
    }

    class Json(
        val scanner: JsonScanner,
    ) : Mode
}

private class Failure(
    val kind: FrameErrorKind,
) : RuntimeException(null, null, false, false)

/** A growing byte buffer whose front is dropped as records are taken. */
internal class Bytes {
    var array = ByteArray(0)
    var length = 0

    operator fun get(index: Int): Int = array[index].toInt() and 0xFF

    fun append(
        bytes: ByteArray,
        from: Int = 0,
        to: Int = bytes.size,
    ) {
        val needed = length + to - from
        if (needed > array.size) array = array.copyOf(maxOf(needed, array.size * 2))
        System.arraycopy(bytes, from, array, length, to - from)
        length = needed
    }

    fun appendCodePoint(point: Int) {
        val bytes =
            when {
                point < 0x80 -> byteArrayOf(point.toByte())
                point < 0x800 -> byteArrayOf((0xC0 or (point shr 6)).toByte(), (0x80 or (point and 0x3F)).toByte())
                point < 0x10000 ->
                    byteArrayOf(
                        (0xE0 or (point shr 12)).toByte(),
                        (0x80 or ((point shr 6) and 0x3F)).toByte(),
                        (0x80 or (point and 0x3F)).toByte(),
                    )
                else ->
                    byteArrayOf(
                        (0xF0 or (point shr 18)).toByte(),
                        (0x80 or ((point shr 12) and 0x3F)).toByte(),
                        (0x80 or ((point shr 6) and 0x3F)).toByte(),
                        (0x80 or (point and 0x3F)).toByte(),
                    )
            }
        append(bytes)
    }

    fun drop(count: Int) {
        System.arraycopy(array, count, array, 0, length - count)
        length -= count
    }

    fun clear() {
        array = ByteArray(0)
        length = 0
    }
}

/**
 * Calls `line` with each complete line, and with the rest at the end of the
 * input, and returns the number of bytes consumed.
 */
private fun frameLines(
    bytes: Bytes,
    end: Boolean,
    maxLen: Int,
    line: (Int, Int) -> Unit,
): Int {
    var start = 0
    while (true) {
        var newline = start
        while (newline < bytes.length && bytes[newline] != '\n'.code) newline++
        if (newline == bytes.length) break
        val to = if (newline > start && bytes[newline - 1] == '\r'.code) newline - 1 else newline
        if (to - start > maxLen) throw Failure(FrameErrorKind.TooLong(maxLen))
        line(start, to)
        start = newline + 1
    }
    val to = if (bytes.length > start && bytes[bytes.length - 1] == '\r'.code) bytes.length - 1 else bytes.length
    if (to - start > maxLen) throw Failure(FrameErrorKind.TooLong(maxLen))
    if (end && start < bytes.length) {
        line(start, to)
        start = bytes.length
    }
    return start
}

private enum class ArrayState {
    UNKNOWN,
    NONE,
    ELEMENT_OR_END,
    ELEMENT,
    COMMA_OR_END,
    CLOSED,
}

private class Value(
    var start: Int,
    var scanned: Int,
    val scalar: Boolean,
) {
    var inString = false
    var escaped = false
}

internal class JsonScanner {
    private var array = ArrayState.UNKNOWN
    private var value: Value? = null
    private val closers = ArrayList<Int>()

    fun scan(
        bytes: Bytes,
        end: Boolean,
        maxLen: Int,
        emit: (Int, Int) -> Unit,
    ): Int {
        var position = value?.scanned ?: 0
        while (true) {
            val current = value
            if (current != null) {
                val close = scanValue(bytes, position, current)
                if (close != null) {
                    val start = current.start
                    if (close - start > maxLen) throw Failure(FrameErrorKind.TooLong(maxLen))
                    value = null
                    emit(start, close)
                    array = if (array == ArrayState.NONE) ArrayState.NONE else ArrayState.COMMA_OR_END
                    position = close
                    continue
                }
                if (bytes.length - current.start > maxLen) throw Failure(FrameErrorKind.TooLong(maxLen))
                if (!end) {
                    val start = current.start
                    current.scanned = bytes.length - start
                    current.start = 0
                    return start
                }
                if (!current.scalar || closers.isNotEmpty() || current.inString) throw Failure(FrameErrorKind.UnterminatedJson)
                value = null
                emit(current.start, bytes.length)
                close(true)
                return bytes.length
            }
            while (position < bytes.length && isWhitespace(bytes[position])) position++
            if (position == bytes.length) {
                close(end)
                return bytes.length
            }
            val byte = bytes[position]
            when {
                array == ArrayState.UNKNOWN && byte == '['.code -> {
                    array = ArrayState.ELEMENT_OR_END
                    position++
                }
                (array == ArrayState.ELEMENT_OR_END || array == ArrayState.COMMA_OR_END) && byte == ']'.code -> {
                    array = ArrayState.CLOSED
                    position++
                }
                array == ArrayState.COMMA_OR_END && byte == ','.code -> {
                    array = ArrayState.ELEMENT
                    position++
                }
                array == ArrayState.CLOSED || array == ArrayState.COMMA_OR_END || (array == ArrayState.ELEMENT && byte == ']'.code) ->
                    throw Failure(FrameErrorKind.UnexpectedJson(byte))
                byte == ']'.code || byte == '}'.code || byte == ','.code || byte == ':'.code ->
                    throw Failure(FrameErrorKind.UnexpectedJson(byte))
                else -> {
                    if (array == ArrayState.UNKNOWN) array = ArrayState.NONE
                    value = Value(position, position, byte != '{'.code && byte != '['.code && byte != '"'.code)
                }
            }
        }
    }

    private fun close(end: Boolean) {
        if (end && (array == ArrayState.ELEMENT_OR_END || array == ArrayState.ELEMENT || array == ArrayState.COMMA_OR_END)) {
            throw Failure(FrameErrorKind.UnterminatedJson)
        }
    }

    /**
     * Scans the value from `from` and returns the end of its text once it is
     * complete. A scalar ends before the first byte that cannot continue it,
     * and a closing bracket must match the innermost open one.
     */
    private fun scanValue(
        bytes: Bytes,
        from: Int,
        value: Value,
    ): Int? {
        for (index in from until bytes.length) {
            val byte = bytes[index]
            if (value.scalar) {
                if (isWhitespace(byte) || byte in SCALAR_ENDS) return index
                continue
            }
            if (value.inString) {
                when {
                    value.escaped -> value.escaped = false
                    byte == '\\'.code -> value.escaped = true
                    byte == '"'.code -> {
                        value.inString = false
                        if (closers.isEmpty()) return index + 1
                    }
                }
                continue
            }
            when (byte) {
                '"'.code -> value.inString = true
                '{'.code -> closers.add('}'.code)
                '['.code -> closers.add(']'.code)
                '}'.code, ']'.code -> {
                    if (closers.removeLastOrNull() != byte) throw Failure(FrameErrorKind.UnexpectedJson(byte))
                    if (closers.isEmpty()) return index + 1
                }
            }
        }
        return null
    }
}

private val SCALAR_ENDS = setOf(','.code, ']'.code, '}'.code, '{'.code, '['.code, '"'.code)

private fun isWhitespace(byte: Int): Boolean = byte == 0x20 || byte == 0x09 || byte == 0x0A || byte == 0x0C || byte == 0x0D

/** Why framing stopped, and at which record, counted from 1. */
public class FrameException internal constructor(
    public val kind: FrameErrorKind,
    public val record: Long,
) : RuntimeException("record $record: ${kind.message}")

public sealed interface FrameErrorKind {
    public val message: String

    public data object InvalidUtf8 : FrameErrorKind {
        override val message: String get() = "not valid UTF-8"
    }

    /** The input is not valid in this encoding (#207). */
    public data class InvalidEncoding(
        public val name: String,
    ) : FrameErrorKind {
        override val message: String get() = "not valid $name"
    }

    /** The record is longer than this limit in bytes. */
    public data class TooLong(
        public val limit: Int,
    ) : FrameErrorKind {
        override val message: String get() = "longer than $limit bytes"
    }

    /**
     * A byte that cannot appear here: between JSON values, or a closing
     * bracket that does not match the open one.
     */
    public data class UnexpectedJson(
        public val byte: Int,
    ) : FrameErrorKind {
        override val message: String get() = "unexpected `${byte.toChar()}` between JSON values"
    }

    /** The input ends inside a JSON value or array. */
    public data object UnterminatedJson : FrameErrorKind {
        override val message: String get() = "the input ends inside a JSON value"
    }
}
