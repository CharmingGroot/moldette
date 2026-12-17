package io.github.charminggroot.moldette.regex

import io.github.charminggroot.moldette.core.PatternErrorKind

// The bytes that an instruction, a set and a range of a set count for, as in
// `backtrack/program.rs`, so that both implementations accept the same
// patterns.
private const val INST_SIZE = 32
private const val SET_SIZE = 160
private const val RANGE_SIZE = 8

internal sealed interface Inst {
    class Characters(val set: SearchSet) : Inst

    class Assertion(val look: Look) : Inst

    /** Tries the first target, then the second. */
    class Split(val first: Int, val second: Int) : Inst

    class Jump(val target: Int) : Inst

    class Save(val register: Int) : Inst

    /**
     * Closes a group that started at the position in [register], so that a
     * reference inside the group still sees what the group matched before.
     */
    class Close(val group: Int, val register: Int) : Inst

    /** As many characters of the set as there are, then one fewer at a time. */
    class Run(val set: SearchSet, val min: Long, val max: Long?) : Inst

    /**
     * Leaves the loop when the iteration that started at the position in
     * [register] matched the empty text, as Perl and Java do.
     */
    class LoopEnd(val register: Int, val exit: Int) : Inst

    /**
     * Runs the instructions after this one up to their [End] without a way
     * back into them, and continues at [next].
     */
    class Atomic(val next: Int) : Inst

    /** [behind] holds the widths, in characters, of the text that a look-behind can match. */
    class Around(val behind: Widths?, val isNegative: Boolean, val next: Int) : Inst

    class Backreference(val group: Int, val ignoresCase: Boolean) : Inst

    data object End : Inst
}

/** The least and the most characters that a node can match; [most] is `null` without a bound. */
internal class Widths(val least: Long, val most: Long?)

internal class SearchSet(set: CharSet) {
    private val ranges = set.ranges
    private val ascii = BooleanArray(128) { UnicodeTables.contains(ranges, it) }

    operator fun contains(c: Int): Boolean = if (c < 128) ascii[c] else UnicodeTables.contains(ranges, c)
}

internal class Program(
    val insts: Array<Inst>,
    val slots: Int,
    /** Whether a match can only start at the start of the text. */
    val isAnchored: Boolean,
)

private const val U32_MAX = 0xFFFF_FFFFL

private fun widths(node: Node): Widths =
    when (node) {
        Node.Empty, is Node.Assertion, is Node.Around -> Widths(0, 0)
        is Node.Characters -> Widths(1, 1)
        is Node.Backreference -> Widths(0, null)
        is Node.Group -> widths(node.node)
        is Node.Atomic -> widths(node.node)
        is Node.Concat ->
            node.nodes.map(::widths).fold(Widths(0, 0)) { all, next ->
                val most = if (all.most == null || next.most == null) null else all.most + next.most
                Widths(minOf(all.least + next.least, U32_MAX), most?.takeIf { it <= U32_MAX })
            }
        is Node.Alternation ->
            node.nodes.map(::widths).reduce { all, next ->
                Widths(minOf(all.least, next.least), if (all.most == null || next.most == null) null else maxOf(all.most, next.most))
            }
        is Node.Repeat -> {
            val inner = widths(node.node)
            val most =
                when {
                    inner.most == 0L -> 0L
                    inner.most == null || node.max == null -> null
                    else -> (inner.most * node.max).takeIf { it <= U32_MAX }
                }
            Widths(minOf(inner.least * node.min, U32_MAX), most)
        }
    }

private fun isAnchored(node: Node): Boolean =
    when (node) {
        is Node.Assertion -> node.look == Look.START
        is Node.Concat -> isAnchored(node.nodes[0])
        is Node.Alternation -> node.nodes.all(::isAnchored)
        is Node.Group -> isAnchored(node.node)
        is Node.Atomic -> isAnchored(node.node)
        else -> false
    }

private fun group(
    node: Node,
    index: Int,
): Node? =
    when (node) {
        is Node.Group -> if (node.index == index) node.node else group(node.node, index)
        is Node.Concat -> node.nodes.firstNotNullOfOrNull { group(it, index) }
        is Node.Alternation -> node.nodes.firstNotNullOfOrNull { group(it, index) }
        is Node.Atomic -> group(node.node, index)
        is Node.Repeat -> group(node.node, index)
        is Node.Around -> group(node.node, index)
        else -> null
    }

/**
 * Whether `node` has a match of the empty text in some text. A reference has
 * one when its group has, or when it is inside its own group.
 */
internal fun matchesEmpty(
    node: Node,
    root: Node = node,
    open: List<Int> = emptyList(),
): Boolean =
    when (node) {
        Node.Empty, is Node.Assertion, is Node.Around -> true
        is Node.Characters -> false
        is Node.Concat -> node.nodes.all { matchesEmpty(it, root, open) }
        is Node.Alternation -> node.nodes.any { matchesEmpty(it, root, open) }
        is Node.Group -> matchesEmpty(node.node, root, open + node.index)
        is Node.Atomic -> matchesEmpty(node.node, root, open)
        is Node.Repeat -> node.min == 0L || matchesEmpty(node.node, root, open)
        is Node.Backreference ->
            node.group in open || group(root, node.group)?.let { matchesEmpty(it, root, open + node.group) } ?: true
    }

/** Compiles a tree into at most `limit` bytes, as `backtrack/program.rs` counts them. */
internal class Compiler(
    private val pattern: String,
    private val limit: Long,
    groups: Int,
) {
    private val insts = ArrayList<Inst>()
    private val sets = HashMap<CharSet, SearchSet>()
    private var slots = groups * 2
    private var size = 0L

    fun compile(node: Node): Program {
        group(0, node)
        push(Inst.End)
        return Program(insts.toTypedArray(), slots, isAnchored(node))
    }

    private fun grow(bytes: Int) {
        size += bytes
        if (size > limit) throw RegexSyntaxException(pattern, "the pattern is too large", PatternErrorKind.LIMIT)
    }

    private fun push(inst: Inst): Int {
        grow(INST_SIZE)
        insts.add(inst)
        return insts.size - 1
    }

    private fun register(): Int = slots++

    private fun searchSet(set: CharSet): SearchSet =
        sets.getOrPut(set) {
            grow(SET_SIZE + set.ranges.size / 2 * RANGE_SIZE)
            SearchSet(set)
        }

    private fun group(
        index: Int,
        node: Node,
    ) {
        val register = register()
        push(Inst.Save(register))
        compileNode(node)
        push(Inst.Close(index, register))
    }

    private fun compileNode(node: Node) {
        when (node) {
            Node.Empty -> {}
            is Node.Characters -> push(Inst.Characters(searchSet(node.set)))
            is Node.Assertion -> push(Inst.Assertion(node.look))
            is Node.Concat -> node.nodes.forEach(::compileNode)
            is Node.Alternation -> alternation(node.nodes)
            is Node.Group -> group(node.index, node.node)
            is Node.Atomic -> nested(node.node) { next -> Inst.Atomic(next) }
            is Node.Around -> {
                val behind = if (node.isBehind) widths(node.node) else null
                nested(node.node) { next -> Inst.Around(behind, node.isNegative, next) }
            }
            is Node.Backreference -> push(Inst.Backreference(node.group, node.ignoresCase))
            is Node.Repeat -> repeat(node)
        }
    }

    private fun nested(
        node: Node,
        inst: (Int) -> Inst,
    ) {
        val at = push(Inst.End)
        compileNode(node)
        push(Inst.End)
        insts[at] = inst(insts.size)
    }

    private fun alternation(nodes: List<Node>) {
        val jumps = ArrayList<Int>()
        for (node in nodes.dropLast(1)) {
            val split = push(Inst.End)
            compileNode(node)
            jumps.add(push(Inst.End))
            insts[split] = Inst.Split(split + 1, insts.size)
        }
        compileNode(nodes.last())
        for (jump in jumps) insts[jump] = Inst.Jump(insts.size)
    }

    private fun repeat(repeat: Node.Repeat) {
        val node = repeat.node
        if (node is Node.Characters && repeat.isGreedy) {
            push(Inst.Run(searchSet(node.set), repeat.min, repeat.max))
            return
        }
        val split = { body: Int, exit: Int -> if (repeat.isGreedy) Inst.Split(body, exit) else Inst.Split(exit, body) }
        val copies = if (repeat.max == null) maxOf(repeat.min - 1, 0) else repeat.min
        for (i in 0..<copies) {
            val start = insts.size
            compileNode(node)
            if (insts.size == start) break
        }
        if (repeat.max == null) {
            val register = register()
            val skip = if (repeat.min == 0L) push(Inst.End) else null
            val start = push(Inst.Save(register))
            compileNode(node)
            val end = push(Inst.End)
            val again = push(Inst.End)
            val exit = insts.size
            insts[end] = Inst.LoopEnd(register, exit)
            insts[again] = split(start, exit)
            if (skip != null) insts[skip] = split(start, exit)
            return
        }
        val splits = ArrayList<Int>()
        for (i in repeat.min..<repeat.max) {
            splits.add(push(Inst.End))
            compileNode(node)
        }
        for (at in splits) insts[at] = split(at + 1, insts.size)
    }
}
