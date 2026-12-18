package io.github.charminggroot.moldette.regex

/**
 * Matches a pattern that is anchored at both ends and one-pass: at every
 * choice the next character, or the end of the text, decides the branch, so
 * one scan of the text finds the match and its capture groups (#181).
 *
 * The match is the one the Rust crate finds, as only one path through the
 * pattern can match. Immutable and safe to share between threads; the caller
 * passes the slots of each match.
 */
public class OnePassMatcher internal constructor(
    private val program: OnePassProgram,
) {
    /** The number of slots [match] fills: a start and an end for each capture group, including the whole match. */
    public val slotCount: Int get() = program.slotCount

    /**
     * Whether the whole `text` matches. On a match, `slots[2 * i]` and
     * `slots[2 * i + 1]` hold the start and end of group `i`, or -1 when the
     * group did not take part.
     */
    public fun match(
        text: String,
        slots: IntArray,
    ): Boolean {
        require(slots.size >= program.slotCount) { "slots" }
        slots.fill(-1, 0, program.slotCount)
        val ops = program.ops
        val next = program.next
        val other = program.other
        val sets = program.sets
        val end = text.length
        var pos = 0
        var pc = program.entry
        while (true) {
            when (ops[pc]) {
                CHAR -> {
                    if (pos >= end) return false
                    val c = text.codePointAt(pos)
                    if (!sets[pc]!!.contains(c)) return false
                    pos += Character.charCount(c)
                    pc = next[pc]
                }
                SPLIT ->
                    pc =
                        if (pos < end) {
                            if (sets[pc]!!.contains(text.codePointAt(pos))) next[pc] else other[pc]
                        } else {
                            if (program.endFirst[pc]) next[pc] else other[pc]
                        }
                SAVE -> {
                    slots[other[pc]] = pos
                    pc = next[pc]
                }
                START -> {
                    if (pos != 0) return false
                    pc = next[pc]
                }
                END -> {
                    if (pos != end) return false
                    pc = next[pc]
                }
                else -> {
                    slots[0] = 0
                    slots[1] = end
                    return true
                }
            }
        }
    }

    internal companion object {
        /** The matcher for `ast`, or `null` when the pattern is not anchored at both ends or not one-pass. */
        fun of(
            pattern: String,
            ast: Ast,
            groups: Int,
        ): OnePassMatcher? {
            val node = OnePassLowering(pattern).lower(ast) ?: return null
            val program = OnePassBuilder(groups).build(node) ?: return null
            return if (program.isOnePass()) OnePassMatcher(program) else null
        }
    }
}

private const val CHAR = 0
private const val SPLIT = 1
private const val SAVE = 2
private const val START = 3
private const val END = 4
private const val MATCH = 5

/** Programs above this size are left to RE2/J. */
private const val MAX_INSTRUCTIONS = 10_000

/** A pattern with its flags applied: what the program is built from. */
private sealed interface OnePassNode {
    class Chars(val set: CharSet) : OnePassNode

    data object Start : OnePassNode

    data object End : OnePassNode

    data object Empty : OnePassNode

    class Capture(val index: Int, val node: OnePassNode) : OnePassNode

    class Repeat(val min: Int, val max: Int?, val greedy: Boolean, val node: OnePassNode) : OnePassNode

    class Alternation(val nodes: List<OnePassNode>) : OnePassNode

    class Concat(val nodes: List<OnePassNode>) : OnePassNode
}

/** Applies the flags as [Translator] does; `null` for an assertion other than the start and end of the text. */
private class OnePassLowering(
    private val pattern: String,
) {
    private var flags = FlagState()

    fun lower(ast: Ast): OnePassNode? =
        when (ast) {
            Ast.Empty -> OnePassNode.Empty
            is Ast.SetFlags -> {
                flags = flags.with(ast.flags)
                OnePassNode.Empty
            }
            is Ast.Literal, Ast.Dot, is Ast.ClassPerl, is Ast.ClassUnicode, is Ast.ClassBracketed ->
                OnePassNode.Chars(Translator(pattern, flags).characters(ast)!!)
            is Ast.Assertion -> assertion(ast.kind)
            is Ast.Repetition -> {
                val greedy = if (flags.swapGreed) !ast.greedy else ast.greedy
                lower(ast.ast)?.let { OnePassNode.Repeat(ast.min, ast.max, greedy, it) }
            }
            is Ast.Group -> group(ast)
            is Ast.Alternation -> all(ast.asts)?.let { OnePassNode.Alternation(it) }
            is Ast.Concat -> all(ast.asts)?.let { OnePassNode.Concat(it) }
        }

    private fun all(asts: List<Ast>): List<OnePassNode>? {
        val out = ArrayList<OnePassNode>(asts.size)
        for (ast in asts) out.add(lower(ast) ?: return null)
        return out
    }

    private fun assertion(kind: AssertionKind): OnePassNode? =
        when (kind) {
            AssertionKind.START_TEXT -> OnePassNode.Start
            AssertionKind.END_TEXT -> OnePassNode.End
            AssertionKind.START_LINE -> if (flags.multiLine) null else OnePassNode.Start
            AssertionKind.END_LINE -> if (flags.multiLine) null else OnePassNode.End
            else -> null
        }

    private fun group(group: Ast.Group): OnePassNode? {
        val old = flags
        val kind = group.kind
        if (kind is Ast.GroupKind.NonCapturing) flags = flags.with(kind.flags)
        val node = lower(group.ast)
        flags = old
        return if (node != null && kind is Ast.GroupKind.Capture) OnePassNode.Capture(kind.index, node) else node
    }
}

private class OnePassAbandon : RuntimeException(null, null, false, false)

/** Builds the program from its end, so that each instruction knows the one after it. */
private class OnePassBuilder(
    private val groups: Int,
) {
    private val ops = ArrayList<Int>()
    private val next = ArrayList<Int>()
    private val other = ArrayList<Int>()
    private val chars = ArrayList<CharSet?>()

    fun build(node: OnePassNode): OnePassProgram? =
        try {
            val match = add(MATCH, -1, -1, null)
            val entry = compile(node, match)
            OnePassProgram(
                entry,
                ops.toIntArray(),
                next.toIntArray(),
                other.toIntArray(),
                chars.toTypedArray(),
                groups * 2,
            )
        } catch (_: OnePassAbandon) {
            null
        }

    private fun add(
        op: Int,
        to: Int,
        arg: Int,
        set: CharSet?,
    ): Int {
        if (ops.size >= MAX_INSTRUCTIONS) throw OnePassAbandon()
        ops.add(op)
        next.add(to)
        other.add(arg)
        chars.add(set)
        return ops.size - 1
    }

    private fun split(
        first: Int,
        second: Int,
    ): Int = add(SPLIT, first, second, null)

    private fun compile(
        node: OnePassNode,
        to: Int,
    ): Int =
        when (node) {
            is OnePassNode.Chars -> add(CHAR, to, -1, node.set)
            OnePassNode.Start -> add(START, to, -1, null)
            OnePassNode.End -> add(END, to, -1, null)
            OnePassNode.Empty -> to
            is OnePassNode.Capture -> add(SAVE, compile(node.node, add(SAVE, to, node.index * 2 + 1, null)), node.index * 2, null)
            is OnePassNode.Concat -> node.nodes.foldRight(to) { part, after -> compile(part, after) }
            is OnePassNode.Alternation -> {
                var entry = compile(node.nodes.last(), to)
                for (i in node.nodes.size - 2 downTo 0) entry = split(compile(node.nodes[i], to), entry)
                entry
            }
            is OnePassNode.Repeat -> repeat(node, to)
        }

    private fun repeat(
        node: OnePassNode.Repeat,
        to: Int,
    ): Int {
        var entry = to
        val max = node.max
        if (max == null) {
            val loop = split(-1, -1)
            val body = compile(node.node, loop)
            next[loop] = if (node.greedy) body else to
            other[loop] = if (node.greedy) to else body
            entry = loop
        } else {
            repeat(max - node.min) {
                val body = compile(node.node, entry)
                entry = if (node.greedy) split(body, to) else split(to, body)
            }
        }
        repeat(node.min) { entry = compile(node.node, entry) }
        return entry
    }
}

/** A set of code points with a bit mask for ASCII. */
internal class OnePassSet(
    set: CharSet,
) {
    private var low = 0L
    private var high = 0L
    private val ranges: IntArray

    init {
        val wide = ArrayList<Int>()
        for (i in set.ranges.indices step 2) {
            var start = set.ranges[i]
            val stop = set.ranges[i + 1]
            while (start <= stop && start < 128) {
                if (start < 64) low = low or (1L shl start) else high = high or (1L shl (start - 64))
                start++
            }
            if (start <= stop) {
                wide.add(start)
                wide.add(stop)
            }
        }
        ranges = wide.toIntArray()
    }

    fun contains(c: Int): Boolean {
        if (c < 64) return low and (1L shl c) != 0L
        if (c < 128) return high and (1L shl (c - 64)) != 0L
        var lo = 0
        var hi = ranges.size / 2 - 1
        while (lo <= hi) {
            val mid = (lo + hi) ushr 1
            when {
                c < ranges[mid * 2] -> hi = mid - 1
                c > ranges[mid * 2 + 1] -> lo = mid + 1
                else -> return true
            }
        }
        return false
    }
}

internal class OnePassProgram(
    val entry: Int,
    val ops: IntArray,
    val next: IntArray,
    /** The second branch of a split, or the slot of a save. */
    val other: IntArray,
    private val chars: Array<CharSet?>,
    val slotCount: Int,
) {
    /** For a character, its set; for a split, the characters that take the first branch. */
    val sets = arrayOfNulls<OnePassSet>(ops.size)

    /** For a split, whether the end of the text takes the first branch. */
    val endFirst = BooleanArray(ops.size)

    /**
     * Whether the pattern is anchored at both ends and one-pass, the
     * conditions of Go's `compileOnePass`: every match starts at the start
     * of the text and ends with an end-of-text assertion, no loop matches
     * the empty text, and the branches of every split start with different
     * characters, so the next character decides the branch.
     */
    fun isOnePass(): Boolean {
        val order = zeroWidthOrder() ?: return false
        if (!anchored()) return false
        val first = arrayOfNulls<CharSet>(ops.size)
        val atEnd = BooleanArray(ops.size)
        val matchWithoutEnd = BooleanArray(ops.size)
        for (pc in order) {
            when (ops[pc]) {
                CHAR -> first[pc] = chars[pc]
                END -> {
                    first[pc] = CharSet.EMPTY
                    atEnd[pc] = true
                }
                MATCH -> {
                    first[pc] = CharSet.EMPTY
                    atEnd[pc] = true
                    matchWithoutEnd[pc] = true
                }
                SAVE, START -> {
                    first[pc] = first[next[pc]]
                    atEnd[pc] = atEnd[next[pc]]
                    matchWithoutEnd[pc] = matchWithoutEnd[next[pc]]
                }
                SPLIT -> {
                    val a = next[pc]
                    val b = other[pc]
                    if (atEnd[a] && atEnd[b]) return false
                    if (!first[a]!!.intersect(first[b]!!).isEmpty) return false
                    first[pc] = first[a]!!.union(first[b]!!)
                    atEnd[pc] = atEnd[a] || atEnd[b]
                    matchWithoutEnd[pc] = matchWithoutEnd[a] || matchWithoutEnd[b]
                    sets[pc] = OnePassSet(first[a]!!)
                    endFirst[pc] = atEnd[a]
                }
            }
        }
        if (matchWithoutEnd[entry]) return false
        for (pc in ops.indices) {
            if (ops[pc] == CHAR) {
                if (matchWithoutEnd[next[pc]]) return false
                sets[pc] = OnePassSet(chars[pc]!!)
            }
        }
        return true
    }

    /**
     * The instructions in an order where each comes after the ones its
     * zero-width steps lead to, or `null` when those steps form a loop.
     */
    private fun zeroWidthOrder(): IntArray? {
        val state = ByteArray(ops.size)
        val order = IntArray(ops.size)
        var count = 0
        val stack = IntArray(ops.size * 2)
        for (root in ops.indices) {
            if (state[root] != 0.toByte()) continue
            var top = 0
            stack[top++] = root
            while (top > 0) {
                val pc = stack[top - 1]
                if (state[pc] == 0.toByte()) {
                    state[pc] = 1
                    for (to in zeroWidthSteps(pc)) {
                        when (state[to]) {
                            0.toByte() -> stack[top++] = to
                            1.toByte() -> return null
                        }
                    }
                } else {
                    top--
                    if (state[pc] == 1.toByte()) {
                        state[pc] = 2
                        order[count++] = pc
                    }
                }
            }
        }
        return order
    }

    private fun zeroWidthSteps(pc: Int): IntArray =
        when (ops[pc]) {
            SPLIT -> intArrayOf(next[pc], other[pc])
            SAVE, START, END -> intArrayOf(next[pc])
            else -> IntArray(0)
        }

    /** Whether every path from the entry passes a start-of-text assertion before a character, and no other one exists. */
    private fun anchored(): Boolean {
        val seen = BooleanArray(ops.size)
        val stack = ArrayList<Int>()
        stack.add(entry)
        while (stack.isNotEmpty()) {
            val pc = stack.removeAt(stack.size - 1)
            if (seen[pc]) continue
            seen[pc] = true
            when (ops[pc]) {
                CHAR, END, MATCH -> return false
                SPLIT -> {
                    stack.add(next[pc])
                    stack.add(other[pc])
                }
                SAVE -> stack.add(next[pc])
            }
        }
        return ops.indices.none { ops[it] == START && !seen[it] }
    }
}
