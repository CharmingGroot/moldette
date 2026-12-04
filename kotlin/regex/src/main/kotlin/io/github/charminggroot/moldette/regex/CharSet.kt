package io.github.charminggroot.moldette.regex

/**
 * A set of code points as sorted, non-overlapping, non-adjacent inclusive
 * ranges, like the interval sets of `regex_syntax::hir`.
 */
internal class CharSet private constructor(
    val ranges: IntArray,
) {
    val isEmpty: Boolean get() = ranges.isEmpty()

    /** Whether every code point is ASCII. */
    val isAscii: Boolean get() = ranges.isEmpty() || ranges[ranges.size - 1] <= 0x7F

    fun union(other: CharSet): CharSet = of(ranges + other.ranges)

    fun intersect(other: CharSet): CharSet {
        val out = ArrayList<Int>()
        var i = 0
        var j = 0
        while (i < ranges.size && j < other.ranges.size) {
            val start = maxOf(ranges[i], other.ranges[j])
            val end = minOf(ranges[i + 1], other.ranges[j + 1])
            if (start <= end) {
                out.add(start)
                out.add(end)
            }
            if (ranges[i + 1] < other.ranges[j + 1]) i += 2 else j += 2
        }
        return of(out.toIntArray())
    }

    fun difference(other: CharSet): CharSet = intersect(other.complement())

    fun symmetricDifference(other: CharSet): CharSet = union(other).difference(intersect(other))

    private fun complement(): CharSet {
        val out = ArrayList<Int>()
        var next = 0
        for (i in ranges.indices step 2) {
            if (ranges[i] > next) {
                out.add(next)
                out.add(ranges[i] - 1)
            }
            next = ranges[i + 1] + 1
        }
        if (next <= 0x10FFFF) {
            out.add(next)
            out.add(0x10FFFF)
        }
        return of(out.toIntArray())
    }

    /**
     * The complement within `0..max`. For Unicode classes the surrogates are
     * left out, as Rust `char` has none.
     */
    fun negate(max: Int): CharSet {
        val out = ArrayList<Int>()
        var next = 0
        for (i in ranges.indices step 2) {
            if (ranges[i] > next) addGap(out, next, ranges[i] - 1, max)
            next = ranges[i + 1] + 1
        }
        if (next <= max) addGap(out, next, max, max)
        return of(out.toIntArray())
    }

    private fun addGap(
        out: MutableList<Int>,
        start: Int,
        end: Int,
        max: Int,
    ) {
        if (max <= 0xFF) {
            out.add(start)
            out.add(end)
            return
        }
        if (start < 0xD800) {
            out.add(start)
            out.add(minOf(end, 0xD7FF))
        }
        if (end > 0xDFFF) {
            out.add(maxOf(start, 0xE000))
            out.add(end)
        }
    }

    /** Adds the simple case folding of every code point, as `try_case_fold_simple` does. */
    fun caseFold(): CharSet {
        val added = ArrayList<Int>()
        for (i in ranges.indices step 2) {
            UnicodeTables.forEachFold(ranges[i], ranges[i + 1]) { c ->
                added.add(c)
                added.add(c)
            }
        }
        return if (added.isEmpty()) this else of(ranges + added.toIntArray())
    }

    /** Adds the other case of ASCII letters, as `ClassBytes::case_fold_simple` does. */
    fun asciiCaseFold(): CharSet {
        val added = ArrayList<Int>()
        for (pair in listOf('A'.code..'Z'.code, 'a'.code..'z'.code)) {
            val shifted = if (pair.first == 'A'.code) 32 else -32
            val part = intersect(range(pair.first, pair.last))
            for (i in part.ranges.indices step 2) {
                added.add(part.ranges[i] + shifted)
                added.add(part.ranges[i + 1] + shifted)
            }
        }
        return if (added.isEmpty()) this else of(ranges + added.toIntArray())
    }

    override fun equals(other: Any?): Boolean = other is CharSet && ranges.contentEquals(other.ranges)

    override fun hashCode(): Int = ranges.contentHashCode()

    companion object {
        val EMPTY = CharSet(IntArray(0))

        fun range(
            start: Int,
            end: Int,
        ): CharSet = of(intArrayOf(minOf(start, end), maxOf(start, end)))

        /** Sorts and merges `pairs`, `[start0, end0, ...]`. */
        fun of(pairs: IntArray): CharSet {
            if (pairs.isEmpty()) return EMPTY
            val order = (0..<pairs.size / 2).sortedWith(compareBy({ pairs[it * 2] }, { pairs[it * 2 + 1] }))
            val out = ArrayList<Int>()
            for (k in order) {
                val start = pairs[k * 2]
                val end = pairs[k * 2 + 1]
                if (out.isNotEmpty() && start.toLong() <= out[out.size - 1].toLong() + 1) {
                    if (end > out[out.size - 1]) out[out.size - 1] = end
                } else {
                    out.add(start)
                    out.add(end)
                }
            }
            return CharSet(out.toIntArray())
        }
    }
}
