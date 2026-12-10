package io.github.charminggroot.moldette.framing

import io.github.charminggroot.moldette.core.SpecException
import io.github.charminggroot.moldette.regex.RegexSyntaxException
import io.github.charminggroot.moldette.regex.RustRegex
import java.nio.ByteBuffer
import java.nio.charset.CharacterCodingException
import java.nio.charset.CodingErrorAction
import java.util.function.Consumer

/**
 * Splits an input stream, fed in chunks of bytes, into raw records (#103).
 *
 * A chunk may end anywhere, even inside a UTF-8 sequence; each record is
 * checked as UTF-8 once it is complete. After an error the framer stops and
 * throws that error again. A framer keeps the state of one stream and is not
 * shared between threads.
 */
public class Framer private constructor(
    private val mode: Mode,
) {
    private var maxLen = DEFAULT_MAX_RECORD_LEN
    private val pending = Bytes()
    private var emitted = 0L
    private var error: FrameException? = null
    private val decoder =
        Charsets.UTF_8
            .newDecoder()
            .onMalformedInput(CodingErrorAction.REPORT)
            .onUnmappableCharacter(CodingErrorAction.REPORT)

    /** Fails a record longer than `len` bytes instead of buffering it. */
    public fun maxRecordLen(len: Int): Framer = apply { maxLen = len }

    /**
     * Frames `chunk`, calling `emit` with each record completed by it.
     *
     * @throws FrameException
     */
    public fun push(
        chunk: ByteArray,
        emit: Consumer<String>,
    ) {
        run {
            pending.append(chunk)
            frame(false, emit)
        }
    }

    /**
     * Frames what remains at the end of the input.
     *
     * @throws FrameException
     */
    public fun finish(emit: Consumer<String>) {
        run { frame(true, emit) }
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
                        val text = decode(pending.array, from, to)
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
        emit.accept(decode(bytes, from, to))
        emitted++
    }

    private fun decode(
        bytes: ByteArray,
        from: Int,
        to: Int,
    ): String =
        try {
            decoder.reset()
            decoder.decode(ByteBuffer.wrap(bytes, from, to - from)).toString()
        } catch (_: CharacterCodingException) {
            throw Failure(FrameErrorKind.InvalidUtf8)
        }

    public companion object {
        /** The default of [maxRecordLen]. */
        public const val DEFAULT_MAX_RECORD_LEN: Int = 16 shl 20

        /** One record per line, without its `\n` or `\r\n`. */
        @JvmStatic
        public fun lines(): Framer = Framer(Mode.Lines)

        /**
         * A record starts at a line matching `start`, and each following line
         * that does not match is appended to it after a `\n`. Lines before the
         * first match start a record of their own. The build fails when `start`
         * is not a valid regular expression.
         *
         * @throws SpecException
         */
        @JvmStatic
        public fun multiline(start: String): Framer {
            val regex =
                try {
                    RustRegex.compile(start)
                } catch (e: RegexSyntaxException) {
                    throw SpecException.InvalidPattern("record_start", start, e.kind)
                }
            return Framer(Mode.Multiline(regex))
        }

        /**
         * One record per JSON value, the values separated by whitespace, or one
         * record per element when the input is a single top-level array. Only the
         * boundaries of values are found; their content is left to the parser.
         */
        @JvmStatic
        public fun json(): Framer = Framer(Mode.Json(JsonScanner()))
    }
}

private sealed interface Mode {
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
private class Bytes {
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
    if (bytes.length - start > maxLen) throw Failure(FrameErrorKind.TooLong(maxLen))
    if (end && start < bytes.length) {
        val to = if (bytes[bytes.length - 1] == '\r'.code) bytes.length - 1 else bytes.length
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

private class JsonScanner {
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
