package io.github.charminggroot.moldette.regex

import java.util.TreeMap

// What a search remembers about an instruction at a position, as
// `backtrack/memo.rs` of `moldette-core` does: the position where the program
// from there ends, or one of these.
internal const val FAILS = -1
internal const val UNKNOWN = -2

private fun key(
    pc: Int,
    at: Int,
): Long = (pc.toLong() shl 32) or at.toLong()

/** The outcomes of the splits of one search, in an open-addressing hash table. */
internal class SplitMemo {
    private var keys = LongArray(1 shl 10)
    private var outcomes = IntArray(keys.size) { UNKNOWN }
    private var size = 0

    fun get(
        pc: Int,
        at: Int,
    ): Int = outcomes[slot(key(pc, at))]

    fun put(
        pc: Int,
        at: Int,
        outcome: Int,
    ) {
        if (size * 2 >= keys.size) grow()
        put(key(pc, at), outcome)
    }

    private fun put(
        key: Long,
        outcome: Int,
    ) {
        val slot = slot(key)
        if (outcomes[slot] == UNKNOWN) size++
        keys[slot] = key
        outcomes[slot] = outcome
    }

    private fun slot(key: Long): Int {
        val mask = keys.size - 1
        var slot = ((key * -0x61c8864680b583ebL) ushr 32).toInt() and mask
        while (outcomes[slot] != UNKNOWN && keys[slot] != key) slot = (slot + 1) and mask
        return slot
    }

    private fun grow() {
        val oldKeys = keys
        val oldOutcomes = outcomes
        keys = LongArray(oldKeys.size * 2)
        outcomes = IntArray(keys.size) { UNKNOWN }
        size = 0
        for (i in oldKeys.indices) if (oldOutcomes[i] != UNKNOWN) put(oldKeys[i], oldOutcomes[i])
    }
}

/** The positions from `start` to before `end` where a run has `outcome`. */
internal class KnownRun(
    val start: Int,
    val end: Int,
    val outcome: Int,
)

/** The outcomes of the runs of one search, as ranges of the positions where a run starts. */
internal class RunMemo {
    private val ranges = TreeMap<Long, KnownRun>()

    /** The first range that holds `at` or starts after it. */
    fun next(
        pc: Int,
        at: Int,
    ): KnownRun? {
        val before = ranges.floorEntry(key(pc, at))
        if (before != null && before.key >= key(pc, 0) && at < before.value.end) return before.value
        val after = ranges.ceilingEntry(key(pc, at))
        return after?.takeIf { it.key < key(pc + 1, 0) }?.value
    }

    /** Adds the positions from `first` to before `last`, merged with the ranges that they touch. */
    fun put(
        pc: Int,
        first: Int,
        last: Int,
        outcome: Int,
    ) {
        var start = first
        var end = last
        val after = ranges[key(pc, end)]
        if (after != null && after.outcome == outcome) {
            ranges.remove(key(pc, end))
            end = after.end
        }
        while (true) {
            val before = ranges.lowerEntry(key(pc, end))?.takeIf { it.key >= key(pc, 0) } ?: break
            val known = before.value
            if (known.end < start || (known.end == start && known.outcome != outcome)) break
            ranges.remove(before.key)
            start = minOf(start, known.start)
            end = maxOf(end, known.end)
        }
        ranges[key(pc, start)] = KnownRun(start, end, outcome)
    }
}
