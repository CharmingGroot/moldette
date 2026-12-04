package io.github.charminggroot.moldette.regex

import java.io.DataInputStream

/**
 * The Unicode tables of the Rust `regex-syntax` crate, written by
 * `generate_unicode_tables.py`. Each set is a sorted array of inclusive
 * ranges, `[start0, end0, start1, end1, ...]`.
 */
internal object UnicodeTables {
    private val sets = HashMap<String, IntArray>()
    private val maps = HashMap<String, Map<String, String>>()
    @PublishedApi internal val foldKeys: IntArray
    @PublishedApi internal val foldStarts: IntArray
    @PublishedApi internal val foldValues: IntArray

    init {
        val stream =
            UnicodeTables::class.java.getResourceAsStream("unicode.bin")
                ?: error("unicode.bin is missing")
        DataInputStream(stream.buffered()).use { input ->
            val magic = ByteArray(4)
            input.readFully(magic)
            check(String(magic, Charsets.US_ASCII) == "MRU1") { "unicode.bin has an unknown format" }
            repeat(input.readUnsignedShort()) {
                val name = input.readUTF()
                val ranges = IntArray(input.varint() * 2)
                var previous = 0
                for (i in ranges.indices step 2) {
                    ranges[i] = previous + input.varint()
                    ranges[i + 1] = ranges[i] + input.varint()
                    previous = ranges[i + 1]
                }
                sets[name] = ranges
            }
            repeat(input.readUnsignedShort()) {
                val name = input.readUTF()
                val pairs = LinkedHashMap<String, String>()
                repeat(input.varint()) { pairs[input.readUTF()] = input.readUTF() }
                maps[name] = pairs
            }
            val count = input.varint()
            foldKeys = IntArray(count)
            foldStarts = IntArray(count + 1)
            val values = ArrayList<Int>()
            for (i in 0..<count) {
                foldKeys[i] = input.varint()
                foldStarts[i] = values.size
                repeat(input.varint()) { values.add(input.varint()) }
            }
            foldStarts[count] = values.size
            foldValues = values.toIntArray()
        }
    }

    fun set(name: String): IntArray? = sets[name]

    fun map(name: String): Map<String, String>? = maps[name]

    /** The characters that `c` maps to under simple case folding, or an empty array. */
    fun fold(c: Int): IntArray {
        val i = foldKeys.binarySearch(c)
        return if (i < 0) IntArray(0) else foldValues.copyOfRange(foldStarts[i], foldStarts[i + 1])
    }

    /** Calls `action` with every character that a character from `start` to `end` maps to. */
    inline fun forEachFold(
        start: Int,
        end: Int,
        action: (Int) -> Unit,
    ) {
        var i = foldKeys.binarySearch(start).let { if (it < 0) -it - 1 else it }
        while (i < foldKeys.size && foldKeys[i] <= end) {
            for (k in foldStarts[i]..<foldStarts[i + 1]) action(foldValues[k])
            i++
        }
    }

    /** Whether any character from `start` to `end` has a case mapping. */
    fun hasFold(
        start: Int,
        end: Int,
    ): Boolean {
        val i = foldKeys.binarySearch(start)
        if (i >= 0) return true
        val next = -i - 1
        return next < foldKeys.size && foldKeys[next] <= end
    }

    fun contains(
        set: IntArray,
        c: Int,
    ): Boolean {
        var low = 0
        var high = set.size / 2 - 1
        while (low <= high) {
            val mid = (low + high) ushr 1
            when {
                c < set[mid * 2] -> high = mid - 1
                c > set[mid * 2 + 1] -> low = mid + 1
                else -> return true
            }
        }
        return false
    }

    private fun DataInputStream.varint(): Int {
        var result = 0
        var shift = 0
        while (true) {
            val byte = readUnsignedByte()
            result = result or ((byte and 0x7F) shl shift)
            if (byte and 0x80 == 0) return result
            shift += 7
        }
    }
}

/** `char::is_whitespace` of Rust: the White_Space property. */
internal fun isRustWhitespace(c: Int): Boolean = UnicodeTables.contains(UnicodeTables.set("perl:space")!!, c)

/** `char::is_alphabetic` of Rust: the Alphabetic property. */
internal fun isRustAlphabetic(c: Int): Boolean = UnicodeTables.contains(UnicodeTables.set("bool:Alphabetic")!!, c)

/** `char::is_alphanumeric` of Rust: Alphabetic, or a number (Nd, Nl, No). */
internal fun isRustAlphanumeric(c: Int): Boolean =
    isRustAlphabetic(c) || UnicodeTables.contains(UnicodeTables.set("gc:Number")!!, c)
