package io.github.charminggroot.moldette.regex

// The syntax tree of a pattern, as `regex_syntax::ast` builds it.

internal enum class Flag { CASE_INSENSITIVE, MULTI_LINE, DOT_MATCHES_NEW_LINE, SWAP_GREED, UNICODE, CRLF, IGNORE_WHITESPACE }

/** A flag, or `null` for a negation (`-`). */
internal class Flags(val items: List<Flag?>) {
    fun state(flag: Flag): Boolean? {
        var negated = false
        for (item in items) {
            if (item == null) {
                negated = true
            } else if (item == flag) {
                return !negated
            }
        }
        return null
    }
}

internal enum class AssertionKind {
    START_LINE, END_LINE, START_TEXT, END_TEXT, WORD_BOUNDARY, NOT_WORD_BOUNDARY,
    WORD_BOUNDARY_START, WORD_BOUNDARY_END, WORD_BOUNDARY_START_ANGLE, WORD_BOUNDARY_END_ANGLE,
    WORD_BOUNDARY_START_HALF, WORD_BOUNDARY_END_HALF,
}

internal enum class PerlKind { DIGIT, SPACE, WORD }

internal enum class AsciiKind(val ranges: IntArray) {
    ALNUM(intArrayOf('0'.code, '9'.code, 'A'.code, 'Z'.code, 'a'.code, 'z'.code)),
    ALPHA(intArrayOf('A'.code, 'Z'.code, 'a'.code, 'z'.code)),
    ASCII(intArrayOf(0x00, 0x7F)),
    BLANK(intArrayOf('\t'.code, '\t'.code, ' '.code, ' '.code)),
    CNTRL(intArrayOf(0x00, 0x1F, 0x7F, 0x7F)),
    DIGIT(intArrayOf('0'.code, '9'.code)),
    GRAPH(intArrayOf('!'.code, '~'.code)),
    LOWER(intArrayOf('a'.code, 'z'.code)),
    PRINT(intArrayOf(' '.code, '~'.code)),
    PUNCT(intArrayOf('!'.code, '/'.code, ':'.code, '@'.code, '['.code, '`'.code, '{'.code, '~'.code)),
    SPACE(intArrayOf(0x09, 0x0D, ' '.code, ' '.code)),
    UPPER(intArrayOf('A'.code, 'Z'.code)),
    WORD(intArrayOf('0'.code, '9'.code, 'A'.code, 'Z'.code, '_'.code, '_'.code, 'a'.code, 'z'.code)),
    XDIGIT(intArrayOf('0'.code, '9'.code, 'A'.code, 'F'.code, 'a'.code, 'f'.code)),
    ;

    companion object {
        fun fromName(name: String): AsciiKind? = entries.find { it.name.lowercase() == name }
    }
}

internal sealed interface UnicodeQuery {
    data class OneLetter(val c: Int) : UnicodeQuery

    data class Named(val name: String) : UnicodeQuery

    data class NamedValue(val name: String, val value: String) : UnicodeQuery
}

internal sealed interface Ast {
    data object Empty : Ast

    class SetFlags(val flags: Flags) : Ast

    /** A literal; `hexByte` is set for a `\xHH` escape, which names a byte outside Unicode mode. */
    class Literal(val c: Int, val hexByte: Boolean = false) : Ast

    data object Dot : Ast

    class Assertion(val kind: AssertionKind) : Ast

    class ClassUnicode(val negated: Boolean, val query: UnicodeQuery) : Ast

    class ClassPerl(val kind: PerlKind, val negated: Boolean) : Ast

    class ClassBracketed(val negated: Boolean, var set: ClassSet) : Ast

    class Repetition(val min: Int, val max: Int?, val greedy: Boolean, val ast: Ast) : Ast

    sealed interface GroupKind {
        class Capture(val index: Int, val name: String?) : GroupKind

        class NonCapturing(val flags: Flags) : GroupKind
    }

    class Group(val kind: GroupKind, var ast: Ast = Empty) : Ast

    class Alternation(val asts: MutableList<Ast>) : Ast

    class Concat(val asts: MutableList<Ast>) : Ast
}

internal sealed interface ClassSet {
    class Item(val item: ClassSetItem) : ClassSet

    class BinaryOp(val kind: ClassSetOp, val lhs: ClassSet, val rhs: ClassSet) : ClassSet
}

internal enum class ClassSetOp { INTERSECTION, DIFFERENCE, SYMMETRIC_DIFFERENCE }

internal sealed interface ClassSetItem {
    data object Empty : ClassSetItem

    class Literal(val literal: Ast.Literal) : ClassSetItem

    class Range(val start: Ast.Literal, val end: Ast.Literal) : ClassSetItem

    class Ascii(val kind: AsciiKind, val negated: Boolean) : ClassSetItem

    class Unicode(val cls: Ast.ClassUnicode) : ClassSetItem

    class Perl(val cls: Ast.ClassPerl) : ClassSetItem

    class Bracketed(val cls: Ast.ClassBracketed) : ClassSetItem

    class Union(val items: List<ClassSetItem>) : ClassSetItem
}

/** `can_match_empty` of `moldette-core`: whether the pattern has a match of the empty text in some text (#209). */
internal fun Ast.canMatchEmpty(): Boolean =
    when (this) {
        Ast.Empty, is Ast.SetFlags, is Ast.Assertion -> true
        is Ast.Literal, Ast.Dot, is Ast.ClassUnicode, is Ast.ClassPerl, is Ast.ClassBracketed -> false
        is Ast.Repetition -> min == 0 || ast.canMatchEmpty()
        is Ast.Group -> ast.canMatchEmpty()
        is Ast.Alternation -> asts.any { it.canMatchEmpty() }
        is Ast.Concat -> asts.all { it.canMatchEmpty() }
    }

private val HELD_AT_START = setOf(AssertionKind.START_LINE, AssertionKind.START_TEXT)
private val HELD_AT_END = setOf(AssertionKind.END_LINE, AssertionKind.END_TEXT)

/** `matches_every_text` of `moldette-core`: whether the syntax shows a match in every text (#324). */
internal fun Ast.matchesEveryText(): Boolean = alwaysMatchesEmpty(HELD_AT_START) || alwaysMatchesEmpty(HELD_AT_END)

/** Whether this matches the empty text wherever the assertions [held] hold. */
private fun Ast.alwaysMatchesEmpty(held: Set<AssertionKind>): Boolean =
    when (this) {
        is Ast.Assertion -> kind in held
        is Ast.Repetition -> min == 0 || ast.alwaysMatchesEmpty(held)
        is Ast.Group -> ast.alwaysMatchesEmpty(held)
        is Ast.Alternation -> asts.any { it.alwaysMatchesEmpty(held) }
        is Ast.Concat -> asts.all { it.alwaysMatchesEmpty(held) }
        else -> canMatchEmpty()
    }

internal fun concatAst(asts: MutableList<Ast>): Ast =
    when (asts.size) {
        0 -> Ast.Empty
        1 -> asts[0]
        else -> Ast.Concat(asts)
    }

internal fun alternationAst(asts: MutableList<Ast>): Ast =
    when (asts.size) {
        0 -> Ast.Empty
        1 -> asts[0]
        else -> Ast.Alternation(asts)
    }

internal fun unionItem(items: MutableList<ClassSetItem>): ClassSetItem =
    when (items.size) {
        0 -> ClassSetItem.Empty
        1 -> items[0]
        else -> ClassSetItem.Union(items)
    }
