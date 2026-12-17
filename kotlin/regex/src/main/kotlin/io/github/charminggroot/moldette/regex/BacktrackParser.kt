package io.github.charminggroot.moldette.regex

import io.github.charminggroot.moldette.core.PatternErrorKind

private const val MAX_DEPTH = 251

/** A position in the text that a pattern can require. */
internal enum class Look {
    START, END, START_LF, END_LF, START_CRLF, END_CRLF,
    WORD_ASCII, WORD_ASCII_NEGATE, WORD_UNICODE, WORD_UNICODE_NEGATE,
    WORD_START_ASCII, WORD_END_ASCII, WORD_START_UNICODE, WORD_END_UNICODE,
    WORD_START_HALF_ASCII, WORD_END_HALF_ASCII, WORD_START_HALF_UNICODE, WORD_END_HALF_UNICODE,
}

internal sealed interface Node {
    data object Empty : Node

    class Characters(val set: CharSet) : Node

    class Assertion(val look: Look) : Node

    class Concat(val nodes: List<Node>) : Node

    class Alternation(val nodes: List<Node>) : Node

    class Group(val index: Int, val node: Node) : Node

    class Atomic(val node: Node) : Node

    class Repeat(val min: Long, val max: Long?, val isGreedy: Boolean, val node: Node) : Node

    class Around(val isBehind: Boolean, val isNegative: Boolean, val node: Node) : Node

    class Backreference(val ignoresCase: Boolean) : Node {
        var group: Int = 0
    }
}

/**
 * Parses the syntax of the Rust `regex` crate with look-around,
 * backreferences, atomic groups and possessive repetitions added to it, as
 * `backtrack/parse.rs` of `moldette-core` does. Sets, escapes and assertions
 * are read by [Parser] and [Translator], so they mean the same in both.
 */
internal class BacktrackParser(
    private val pattern: String,
) {
    private var at = 0
    private var flags = FlagState()
    private var ignoresWhitespace = false
    private var depth = 0
    private val references = ArrayList<Pair<Node.Backreference, () -> Int>>()

    val groupNames: MutableList<String?> = arrayListOf(null)

    fun parse(): Node {
        if (pattern.codePoints().anyMatch { it in 0xD800..0xDFFF }) fail()
        val node = alternation()
        if (at < pattern.length) fail()
        for ((reference, group) in references) reference.group = group()
        return node
    }

    private fun fail(kind: PatternErrorKind = PatternErrorKind.SYNTAX): Nothing =
        throw RegexSyntaxException(pattern, "the pattern is rejected", kind)

    private fun peek(): Int? = if (at < pattern.length) pattern.codePointAt(at) else null

    private fun eat(prefix: String): Boolean {
        val found = pattern.startsWith(prefix, at)
        if (found) at += prefix.length
        return found
    }

    /** The index of `c` at or after `from`, which a construct needs. */
    private fun find(
        c: Char,
        from: Int = at,
    ): Int = pattern.indexOf(c, from).also { if (it < 0) fail() }

    private fun skipWhitespace() {
        if (!ignoresWhitespace) return
        while (true) {
            val c = peek() ?: return
            if (isRustWhitespace(c)) {
                at += Character.charCount(c)
            } else if (c == '#'.code) {
                at = pattern.indexOf('\n', at).let { if (it < 0) pattern.length else it }
            } else {
                return
            }
        }
    }

    private fun alternation(): Node {
        depth++
        if (depth > MAX_DEPTH) fail()
        val oldFlags = flags
        val oldWhitespace = ignoresWhitespace
        val branches = arrayListOf(concat())
        while (eat("|")) branches.add(concat())
        flags = oldFlags
        ignoresWhitespace = oldWhitespace
        depth--
        return branches.singleOrNull() ?: Node.Alternation(branches)
    }

    private fun concat(): Node {
        val nodes = ArrayList<Node>()
        while (true) {
            skipWhitespace()
            when (peek()) {
                null, '|'.code, ')'.code -> break
                '*'.code, '+'.code, '?'.code, '{'.code -> fail()
                '('.code -> if (setFlags()) continue
            }
            nodes.add(repeated(atom()))
        }
        return when (nodes.size) {
            0 -> Node.Empty
            1 -> nodes[0]
            else -> Node.Concat(nodes)
        }
    }

    private fun repeated(node: Node): Node {
        skipWhitespace()
        val (min, max) =
            when (peek()) {
                '*'.code -> 0L to null
                '+'.code -> 1L to null
                '?'.code -> 0L to 1L
                '{'.code -> counts()
                else -> return node
            }
        at++
        val isLazy = eat("?")
        val isPossessive = !isLazy && eat("+")
        val repeat = Node.Repeat(min, max, isPossessive || isLazy == flags.swapGreed, node)
        skipWhitespace()
        when (peek()) {
            '*'.code, '+'.code, '?'.code, '{'.code -> fail(PatternErrorKind.NESTED_REPETITION)
        }
        return if (isPossessive) Node.Atomic(repeat) else repeat
    }

    /** Reads `{n}`, `{n,}` or `{n,m}` up to its closing brace. */
    private fun counts(): Pair<Long, Long?> {
        val close = find('}')
        val repetition = parsed("a" + pattern.substring(at, close + 1)) as? Ast.Repetition ?: fail()
        at = close
        return (repetition.min.toLong() and 0xFFFF_FFFFL) to repetition.max?.let { it.toLong() and 0xFFFF_FFFFL }
    }

    private fun parsed(
        text: String,
        ignoreWhitespace: Boolean = false,
    ): Ast =
        try {
            Parser(text, ignoreWhitespace).parse()
        } catch (e: RegexSyntaxException) {
            fail()
        }

    /** Reads a group that only sets flags, such as `(?i)`. */
    private fun setFlags(): Boolean {
        if (!pattern.startsWith("(?", at)) return false
        val end = pattern.indexOfAny(charArrayOf(')', ':', '<', '=', '!', '>', 'P'), at + 2)
        if (end < 0) fail()
        if (pattern[end] != ')') return false
        changeFlags(pattern.substring(at + 2, end))
        at = end + 1
        return true
    }

    private fun changeFlags(text: String) {
        val changed = parsed("(?$text)") as? Ast.SetFlags ?: fail()
        flags = flags.with(changed.flags)
        ignoresWhitespace = changed.flags.state(Flag.IGNORE_WHITESPACE) ?: ignoresWhitespace
    }

    private fun atom(): Node =
        when (val c = peek()) {
            null -> fail()
            '('.code -> group()
            '['.code -> parsedAtom(classEnd())
            '\\'.code -> escape()
            else -> parsedAtom(at + Character.charCount(c))
        }

    private fun group(): Node {
        val oldFlags = flags
        val oldWhitespace = ignoresWhitespace
        eat("(")
        val node =
            when {
                eat("?=") -> Node.Around(isBehind = false, isNegative = false, node = groupBody())
                eat("?!") -> Node.Around(isBehind = false, isNegative = true, node = groupBody())
                eat("?<=") -> Node.Around(isBehind = true, isNegative = false, node = groupBody())
                eat("?<!") -> Node.Around(isBehind = true, isNegative = true, node = groupBody())
                eat("?>") -> Node.Atomic(groupBody())
                eat("?P<") || eat("?<") -> {
                    val end = find('>')
                    val name = pattern.substring(at, end)
                    parsed("(?P<$name>)")
                    if (name in groupNames) fail()
                    at = end + 1
                    capture(name)
                }
                eat("?") -> {
                    val end = find(':')
                    if (end > at) changeFlags(pattern.substring(at, end))
                    at = end + 1
                    groupBody()
                }
                else -> capture(null)
            }
        flags = oldFlags
        ignoresWhitespace = oldWhitespace
        return node
    }

    private fun capture(name: String?): Node {
        val index = groupNames.size
        groupNames.add(name)
        return Node.Group(index, groupBody())
    }

    private fun groupBody(): Node {
        val node = alternation()
        if (!eat(")")) fail()
        return node
    }

    private fun escape(): Node {
        if (at + 1 >= pattern.length) fail()
        val c = pattern.codePointAt(at + 1)
        val after = at + 1 + Character.charCount(c)
        when (c) {
            in '1'.code..'9'.code -> return numbered(at + 1)
            'g'.code -> if (pattern.getOrNull(after) in '0'..'9') return numbered(after)
            'k'.code -> {
                val close =
                    when (pattern.getOrNull(after)) {
                        '<' -> '>'
                        '\'' -> '\''
                        '{' -> '}'
                        else -> fail()
                    }
                val end = find(close, after + 1)
                val name = pattern.substring(after + 1, end)
                return backreference(end + 1) { groupNames.indexOf(name).takeIf { it > 0 } ?: fail() }
            }
        }
        return parsedAtom(after + escapeLength(c, after))
    }

    /** The length of what follows `\` and `c` and belongs to the escape. */
    private fun escapeLength(
        c: Int,
        after: Int,
    ): Int {
        val isBraced = pattern.startsWith("{", after)
        return when (c) {
            'p'.code, 'P'.code, 'x'.code, 'u'.code, 'U'.code ->
                when {
                    isBraced -> pattern.indexOf('}', after).let { if (it < 0) 0 else it + 1 - after }
                    c == 'x'.code -> 2
                    c == 'u'.code -> 4
                    c == 'U'.code -> 8
                    after < pattern.length -> Character.charCount(pattern.codePointAt(after))
                    else -> 0
                }
            'b'.code -> WORD_BOUNDARIES.find { pattern.startsWith(it, after) }?.length ?: 0
            else -> 0
        }
    }

    private fun numbered(start: Int): Node {
        var end = start
        while (pattern.getOrNull(end) in '0'..'9') end++
        val number = pattern.substring(start, end).toIntOrNull() ?: fail()
        return backreference(end) { number.takeIf { it < groupNames.size } ?: fail() }
    }

    /** A reference whose `group` is known once the whole pattern is read. */
    private fun backreference(
        end: Int,
        group: () -> Int,
    ): Node {
        at = end
        return Node.Backreference(flags.caseInsensitive).also { references.add(it to group) }
    }

    /** The end of the bracketed class at the current position, which may nest other classes. */
    private fun classEnd(): Int {
        var depth = 0
        var i = at
        while (i < pattern.length) {
            val c = pattern[i++]
            when {
                c == '[' -> {
                    depth++
                    if (pattern.getOrNull(i) == '^') i++
                    val start = i
                    while (pattern.getOrNull(i) == '-') i++
                    if (i == start && pattern.getOrNull(i) == ']') i++
                }
                c == ']' -> {
                    depth--
                    if (depth == 0) return i
                }
                c == '-' && pattern.getOrNull(i) == '-' -> i++
                c == '#' && ignoresWhitespace -> while (i < pattern.length && pattern[i] != '\n') i++
                else -> {
                    if (c == '\\') i++
                    if (pattern.getOrNull(i) == '-' && i + 1 < pattern.length && pattern[i + 1] != ']' && pattern[i + 1] != '-') {
                        i += if (pattern[i + 1] == '\\') 3 else 2
                    }
                }
            }
        }
        fail()
    }

    /** Reads the pattern up to `end`: one set, literal or assertion. */
    private fun parsedAtom(end: Int): Node {
        if (end > pattern.length) fail()
        val ast = parsed(pattern.substring(at, end), ignoresWhitespace)
        at = end
        if (ast is Ast.Assertion) return Node.Assertion(look(ast.kind))
        val set =
            try {
                Translator(pattern, flags).characters(ast)
            } catch (e: RegexSyntaxException) {
                fail()
            }
        return Node.Characters(set ?: fail())
    }

    private fun look(kind: AssertionKind): Look {
        val isUnicode = flags.unicode
        return when (kind) {
            AssertionKind.START_TEXT -> Look.START
            AssertionKind.END_TEXT -> Look.END
            AssertionKind.START_LINE ->
                if (!flags.multiLine) Look.START else if (flags.crlf) Look.START_CRLF else Look.START_LF
            AssertionKind.END_LINE -> if (!flags.multiLine) Look.END else if (flags.crlf) Look.END_CRLF else Look.END_LF
            AssertionKind.WORD_BOUNDARY -> if (isUnicode) Look.WORD_UNICODE else Look.WORD_ASCII
            AssertionKind.NOT_WORD_BOUNDARY -> if (isUnicode) Look.WORD_UNICODE_NEGATE else Look.WORD_ASCII_NEGATE
            AssertionKind.WORD_BOUNDARY_START, AssertionKind.WORD_BOUNDARY_START_ANGLE ->
                if (isUnicode) Look.WORD_START_UNICODE else Look.WORD_START_ASCII
            AssertionKind.WORD_BOUNDARY_END, AssertionKind.WORD_BOUNDARY_END_ANGLE ->
                if (isUnicode) Look.WORD_END_UNICODE else Look.WORD_END_ASCII
            AssertionKind.WORD_BOUNDARY_START_HALF ->
                if (isUnicode) Look.WORD_START_HALF_UNICODE else Look.WORD_START_HALF_ASCII
            AssertionKind.WORD_BOUNDARY_END_HALF ->
                if (isUnicode) Look.WORD_END_HALF_UNICODE else Look.WORD_END_HALF_ASCII
        }
    }

    private companion object {
        val WORD_BOUNDARIES = listOf("{start}", "{end}", "{start-half}", "{end-half}")
    }
}
