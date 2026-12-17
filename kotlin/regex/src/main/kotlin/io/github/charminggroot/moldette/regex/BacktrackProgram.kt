package io.github.charminggroot.moldette.regex

import io.github.charminggroot.moldette.core.PatternErrorKind

// The bytes that an instruction, a set and a range of a set count for, as in
// `backtrack/program.rs`, so that both implementations accept the same
// patterns.
private const val INST_SIZE = 32
private const val SET_SIZE = 160
private const val RANGE_SIZE = 8

/**
 * What a search may remember about an instruction, as the way it goes on from
 * a position has to depend on the position alone.
 */
internal enum class MemoUse {
    /**
     * Nothing: the pattern has a backreference, the instruction is in a
     * look-behind, which has to end at one position, or it is in an iteration
     * that may be empty, whose end depends on where it started.
     */
    NEVER,

    /** Where it fails. The groups it sets are not remembered. */
    FAILURE,

    /**
     * Where it fails and where its lookaround or atomic group ends, as
     * neither has a group whose text is kept.
     */
    OUTCOME,
}

internal sealed interface Inst {
    class Characters(val set: SearchSet) : Inst

    class Assertion(val look: Look) : Inst

    /** Tries the first target, then the second. */
    class Split(val first: Int, val second: Int, val memo: MemoUse) : Inst

    class Jump(val target: Int) : Inst

    class Save(val register: Int) : Inst

    /**
     * Closes a group that started at the position in [register], so that a
     * reference inside the group still sees what the group matched before.
     */
    class Close(val group: Int, val register: Int) : Inst

    /** As many characters of the set as there are, then one fewer at a time. */
    class Run(val set: SearchSet, val min: Long, val max: Long?, val memo: MemoUse) : Inst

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
    /** The characters that a match starts with, unless it can start with any or be empty. */
    val first: SearchSet?,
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

/**
 * Whether a node can match without a character, and the characters that a
 * match with one starts with, `null` being any.
 */
private class First(val isEmpty: Boolean, val set: CharSet?)

private fun join(
    left: CharSet?,
    right: CharSet?,
): CharSet? = if (left == null || right == null) null else left.union(right)

private fun first(node: Node): First =
    when (node) {
        Node.Empty, is Node.Assertion, is Node.Around -> First(true, CharSet.EMPTY)
        is Node.Backreference -> First(true, null)
        is Node.Characters -> First(false, node.set)
        is Node.Group -> first(node.node)
        is Node.Atomic -> first(node.node)
        is Node.Repeat -> first(node.node).let { First(it.isEmpty || node.min == 0L, it.set) }
        is Node.Concat -> {
            var all: CharSet? = CharSet.EMPTY
            var isEmpty = true
            for (part in node.nodes) {
                val next = first(part)
                all = join(all, next.set)
                if (!next.isEmpty) {
                    isEmpty = false
                    break
                }
            }
            First(isEmpty, all)
        }
        is Node.Alternation ->
            node.nodes.map(::first).reduce { all, next -> First(all.isEmpty || next.isEmpty, join(all.set, next.set)) }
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

/** Whether `node` or a node inside it is one that `isWanted` accepts. */
private fun has(
    node: Node,
    isWanted: (Node) -> Boolean,
): Boolean =
    isWanted(node) ||
        when (node) {
            is Node.Concat -> node.nodes.any { has(it, isWanted) }
            is Node.Alternation -> node.nodes.any { has(it, isWanted) }
            is Node.Group -> has(node.node, isWanted)
            is Node.Atomic -> has(node.node, isWanted)
            is Node.Repeat -> has(node.node, isWanted)
            is Node.Around -> has(node.node, isWanted)
            else -> false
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
    private var remembers = false
    private var memo = MemoUse.NEVER

    fun compile(node: Node): Program {
        remembers = !has(node) { it is Node.Backreference }
        if (remembers) memo = MemoUse.FAILURE
        group(0, node)
        push(Inst.End)
        val first = first(node)
        return Program(insts.toTypedArray(), slots, isAnchored(node), if (first.isEmpty) null else first.set?.let(::SearchSet))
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
            is Node.Atomic -> nested(node.node, isBehind = false, isNegative = false) { next -> Inst.Atomic(next) }
            is Node.Around -> {
                val behind = if (node.isBehind) widths(node.node) else null
                nested(node.node, node.isBehind, node.isNegative) { next -> Inst.Around(behind, node.isNegative, next) }
            }
            is Node.Backreference -> push(Inst.Backreference(node.group, node.ignoresCase))
            is Node.Repeat -> repeat(node)
        }
    }

    /** Compiles `node` as a program of its own, which ends with an `End`, after the instruction `inst`. */
    private fun nested(
        node: Node,
        isBehind: Boolean,
        isNegative: Boolean,
        inst: (Int) -> Inst,
    ) {
        val outer = memo
        memo =
            when {
                !remembers || isBehind -> MemoUse.NEVER
                isNegative || !has(node) { it is Node.Group } -> MemoUse.OUTCOME
                else -> MemoUse.FAILURE
            }
        val at = push(Inst.End)
        compileNode(node)
        memo = outer
        push(Inst.End)
        insts[at] = inst(insts.size)
    }

    private fun alternation(nodes: List<Node>) {
        val jumps = ArrayList<Int>()
        for (node in nodes.dropLast(1)) {
            val split = push(Inst.End)
            compileNode(node)
            jumps.add(push(Inst.End))
            insts[split] = Inst.Split(split + 1, insts.size, memo)
        }
        compileNode(nodes.last())
        for (jump in jumps) insts[jump] = Inst.Jump(insts.size)
    }

    private fun repeat(repeat: Node.Repeat) {
        val node = repeat.node
        if (node is Node.Characters && repeat.isGreedy) {
            val set = searchSet(node.set)
            if (repeat.max == null && repeat.min > 0) {
                push(if (repeat.min == 1L) Inst.Characters(set) else Inst.Run(set, repeat.min, repeat.min, MemoUse.NEVER))
            }
            push(if (repeat.max == null) Inst.Run(set, 0, null, memo) else Inst.Run(set, repeat.min, repeat.max, MemoUse.NEVER))
            return
        }
        val memo = memo
        val split = { body: Int, exit: Int ->
            if (repeat.isGreedy) Inst.Split(body, exit, memo) else Inst.Split(exit, body, memo)
        }
        val copies = if (repeat.max == null) maxOf(repeat.min - 1, 0) else repeat.min
        for (i in 0..<copies) {
            val start = insts.size
            compileNode(node)
            if (insts.size == start) break
        }
        if (repeat.max == null) {
            val skip = if (repeat.min == 0L) push(Inst.End) else null
            val start = insts.size
            val register = if (matchesEmpty(node)) register() else null
            if (register != null) {
                push(Inst.Save(register))
                this.memo = MemoUse.NEVER
            }
            compileNode(node)
            this.memo = memo
            val end = if (register != null) push(Inst.End) else null
            val again = push(Inst.End)
            val exit = insts.size
            if (register != null && end != null) insts[end] = Inst.LoopEnd(register, exit)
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
