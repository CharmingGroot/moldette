package io.github.charminggroot.moldette.regex

private const val BRANCH = 0
private const val SLOT = 1
private const val RUN = 2
private const val ENTRY = 4
private const val NONE = -1

private val WORD = UnicodeClasses.perlWord().ranges

/** Thrown when a search runs out of steps; never leaves [BacktrackMatcher]. */
private class OutOfSteps : RuntimeException(null, null, false, false)

private val OUT_OF_STEPS = OutOfSteps()

/**
 * Searches one text for a [BacktrackRegex]. All searches of a matcher share
 * the steps it was made with. A matcher is used by one thread.
 */
public class BacktrackMatcher internal constructor(
    private val program: Program,
    private val text: String,
    /** The steps that are left. */
    public var steps: Long,
) {
    /** The outcome of [find]. */
    public enum class Result { MATCH, NO_MATCH, OUT_OF_STEPS }

    private val slots = IntArray(program.slots)

    /**
     * What to undo when a way fails, four numbers for each entry: its kind,
     * the instruction or the slot, the position or the old value, and the
     * least position of a run.
     */
    private var undo = IntArray(16 * ENTRY)
    private var undoSize = 0

    // Where `run` and `backtrack` leave the search.
    private var at = 0
    private var pc = 0

    /** Finds the first match that starts at or after `start`. */
    public fun find(start: Int): Result {
        slots.fill(NONE)
        undoSize = 0
        var from = start
        try {
            while (true) {
                if (run(0, from, NONE)) return Result.MATCH
                if (program.isAnchored || from >= text.length) return Result.NO_MATCH
                from += Character.charCount(text.codePointAt(from))
            }
        } catch (_: OutOfSteps) {
            return Result.OUT_OF_STEPS
        }
    }

    /** The start of a group of the last match, or -1 when it did not take part. */
    public fun start(group: Int): Int = slots[group * 2]

    /** The end of a group of the last match, or -1 when it did not take part. */
    public fun end(group: Int): Int = slots[group * 2 + 1]

    /** The text of a group of the last match, or `null` when it did not take part. */
    public fun group(group: Int): String? = if (start(group) < 0) null else text.substring(start(group), end(group))

    private fun step() {
        if (steps == 0L) throw OUT_OF_STEPS
        steps--
    }

    private fun charAt(index: Int): Int = if (index < text.length) text.codePointAt(index) else NONE

    private fun charBefore(index: Int): Int = if (index > 0) text.codePointBefore(index) else NONE

    private fun push(
        kind: Int,
        target: Int,
        value: Int,
        least: Int,
    ) {
        if (undoSize + ENTRY > undo.size) undo = undo.copyOf(undo.size * 2)
        undo[undoSize] = kind
        undo[undoSize + 1] = target
        undo[undoSize + 2] = value
        undo[undoSize + 3] = least
        undoSize += ENTRY
    }

    private fun save(
        slot: Int,
        value: Int,
    ) {
        push(SLOT, slot, slots[slot], 0)
        slots[slot] = value
    }

    /**
     * Runs the program from `startPc` to its end, at `target` unless it is
     * [NONE], and leaves the position there in [at]. The ways not tried yet
     * stay in [undo] above its size at the start.
     */
    private fun run(
        startPc: Int,
        startAt: Int,
        target: Int,
    ): Boolean {
        val base = undoSize
        var pc = startPc
        var at = startAt
        while (true) {
            step()
            val matches =
                when (val inst = program.insts[pc]) {
                    Inst.End -> {
                        if (target == NONE || target == at) {
                            this.at = at
                            return true
                        }
                        false
                    }
                    is Inst.Characters -> {
                        val c = charAt(at)
                        val isMember = c >= 0 && c in inst.set
                        if (isMember) {
                            at += Character.charCount(c)
                            pc++
                        }
                        isMember
                    }
                    is Inst.Assertion -> {
                        pc++
                        isAt(inst.look, at)
                    }
                    is Inst.Split -> {
                        push(BRANCH, inst.second, at, 0)
                        pc = inst.first
                        true
                    }
                    is Inst.Jump -> {
                        pc = inst.target
                        true
                    }
                    is Inst.Save -> {
                        save(inst.register, at)
                        pc++
                        true
                    }
                    is Inst.Close -> {
                        save(inst.group * 2, slots[inst.register])
                        save(inst.group * 2 + 1, at)
                        pc++
                        true
                    }
                    is Inst.LoopEnd -> {
                        pc = if (slots[inst.register] == at) inst.exit else pc + 1
                        true
                    }
                    is Inst.Run -> {
                        pc++
                        val end = runEnd(inst, pc, at)
                        at = end
                        end != NONE
                    }
                    is Inst.Atomic -> {
                        val start = undoSize
                        val found = run(pc + 1, at, NONE)
                        close(start)
                        at = this.at
                        pc = inst.next
                        found
                    }
                    is Inst.Around -> {
                        val start = undoSize
                        val found =
                            if (inst.behind == null) run(pc + 1, at, NONE) else runBehind(pc + 1, at, inst.behind)
                        if (inst.isNegative) rollBack(start) else close(start)
                        pc = inst.next
                        found != inst.isNegative
                    }
                    is Inst.Backreference -> {
                        val end = backreference(inst, at)
                        at = end
                        pc++
                        end != NONE
                    }
                }
            if (!matches) {
                if (!backtrack(base)) return false
                pc = this.pc
                at = this.at
            }
        }
    }

    /** Goes back to the last way not tried yet above `base`, into [pc] and [at]. */
    private fun backtrack(base: Int): Boolean {
        while (undoSize > base) {
            undoSize -= ENTRY
            val target = undo[undoSize + 1]
            val value = undo[undoSize + 2]
            when (undo[undoSize]) {
                SLOT -> slots[target] = value
                BRANCH -> {
                    pc = target
                    at = value
                    return true
                }
                else -> {
                    pc = target
                    at = value - Character.charCount(text.codePointBefore(value))
                    if (at > undo[undoSize + 3]) {
                        undo[undoSize + 2] = at
                        undoSize += ENTRY
                    }
                    return true
                }
            }
        }
        return false
    }

    /** Gives up the ways above `start` and restores the slots. */
    private fun rollBack(start: Int) {
        while (undoSize > start) {
            undoSize -= ENTRY
            if (undo[undoSize] == SLOT) slots[undo[undoSize + 1]] = undo[undoSize + 2]
        }
    }

    /** Gives up the ways above `start` and keeps how to restore the slots. */
    private fun close(start: Int) {
        var kept = start
        for (i in start..<undoSize step ENTRY) {
            if (undo[i] != SLOT) continue
            undo.copyInto(undo, kept, i, i + ENTRY)
            kept += ENTRY
        }
        undoSize = kept
    }

    /** The end of the longest run at `start`, or [NONE] when it is too short. */
    private fun runEnd(
        run: Inst.Run,
        next: Int,
        start: Int,
    ): Int {
        var end = start
        var least = start
        var count = 0L
        while (run.max == null || count < run.max) {
            step()
            val c = charAt(end)
            if (c < 0 || c !in run.set) break
            end += Character.charCount(c)
            count++
            if (count == run.min) least = end
        }
        if (count < run.min) return NONE
        if (end > least) push(RUN, next, end, least)
        return end
    }

    /** Whether the program from `pc` matches a text that ends at `at`, from the shortest text to the longest. */
    private fun runBehind(
        pc: Int,
        at: Int,
        widths: Widths,
    ): Boolean {
        var start = at
        var width = 0L
        while (widths.most == null || width <= widths.most) {
            if (width >= widths.least && run(pc, start, at)) return true
            step()
            val c = charBefore(start)
            if (c < 0) break
            start -= Character.charCount(c)
            width++
        }
        return false
    }

    private fun backreference(
        reference: Inst.Backreference,
        start: Int,
    ): Int {
        var i = slots[reference.group * 2]
        if (i < 0) return NONE
        var at = start
        while (i < slots[reference.group * 2 + 1]) {
            step()
            val expected = text.codePointAt(i)
            val c = charAt(at)
            if (c != expected && !(reference.ignoresCase && c >= 0 && foldsTo(c, expected))) return NONE
            i += Character.charCount(expected)
            at += Character.charCount(c)
        }
        return at
    }

    private fun foldsTo(
        c: Int,
        expected: Int,
    ): Boolean {
        var found = false
        UnicodeTables.forEachFold(c, c) { if (it == expected) found = true }
        return found
    }

    private fun isAt(
        look: Look,
        at: Int,
    ): Boolean {
        val before = charBefore(at)
        val after = charAt(at)
        return when (look) {
            Look.START -> at == 0
            Look.END -> after < 0
            Look.START_LF -> before < 0 || before == '\n'.code
            Look.END_LF -> after < 0 || after == '\n'.code
            Look.START_CRLF -> before < 0 || before == '\n'.code || (before == '\r'.code && after != '\n'.code)
            Look.END_CRLF -> after < 0 || after == '\r'.code || (after == '\n'.code && before != '\r'.code)
            Look.WORD_ASCII -> isAsciiWord(before) != isAsciiWord(after)
            Look.WORD_ASCII_NEGATE -> isAsciiWord(before) == isAsciiWord(after)
            Look.WORD_UNICODE -> isWord(before) != isWord(after)
            Look.WORD_UNICODE_NEGATE -> isWord(before) == isWord(after)
            Look.WORD_START_ASCII -> !isAsciiWord(before) && isAsciiWord(after)
            Look.WORD_END_ASCII -> isAsciiWord(before) && !isAsciiWord(after)
            Look.WORD_START_UNICODE -> !isWord(before) && isWord(after)
            Look.WORD_END_UNICODE -> isWord(before) && !isWord(after)
            Look.WORD_START_HALF_ASCII -> !isAsciiWord(before)
            Look.WORD_END_HALF_ASCII -> !isAsciiWord(after)
            Look.WORD_START_HALF_UNICODE -> !isWord(before)
            Look.WORD_END_HALF_UNICODE -> !isWord(after)
        }
    }

    private fun isWord(c: Int): Boolean = c >= 0 && UnicodeTables.contains(WORD, c)

    private fun isAsciiWord(c: Int): Boolean =
        c in 'a'.code..'z'.code || c in 'A'.code..'Z'.code || c in '0'.code..'9'.code || c == '_'.code
}
