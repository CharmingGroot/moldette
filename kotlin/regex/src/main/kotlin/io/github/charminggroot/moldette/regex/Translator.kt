package io.github.charminggroot.moldette.regex

import io.github.charminggroot.moldette.core.PatternErrorKind

// Gives a syntax tree the meaning `regex_syntax::hir::translate` gives it for
// the `regex` crate (Unicode on, UTF-8 matches only, `\n` as line
// terminator), and writes it in RE2/J syntax. Classes and case-insensitive
// literals are written as explicit ranges, so RE2/J flags and Unicode tables
// are not used; constructs RE2/J cannot express are rejected.

private const val MAX_UNICODE = 0x10FFFF
private const val MAX_BYTE = 0xFF

/** RE2/J rejects a repetition count above this. */
private const val RE2J_MAX_REPEAT = 1000

internal data class FlagState(
    val caseInsensitive: Boolean = false,
    val multiLine: Boolean = false,
    val dotMatchesNewLine: Boolean = false,
    val swapGreed: Boolean = false,
    val unicode: Boolean = true,
    val crlf: Boolean = false,
) {
    fun with(flags: Flags): FlagState =
        FlagState(
            caseInsensitive = flags.state(Flag.CASE_INSENSITIVE) ?: caseInsensitive,
            multiLine = flags.state(Flag.MULTI_LINE) ?: multiLine,
            dotMatchesNewLine = flags.state(Flag.DOT_MATCHES_NEW_LINE) ?: dotMatchesNewLine,
            swapGreed = flags.state(Flag.SWAP_GREED) ?: swapGreed,
            unicode = flags.state(Flag.UNICODE) ?: unicode,
            crlf = flags.state(Flag.CRLF) ?: crlf,
        )
}

internal class Translation(
    val re2j: String,
    /** The name of each capture group by index; index 0, the whole match, has none. */
    val captureNames: List<String?>,
)

internal class Translator(
    private val pattern: String,
    private var flags: FlagState = FlagState(),
) {
    private val names = arrayListOf<String?>(null)

    fun translate(ast: Ast): Translation {
        val re2j = emit(ast)
        return Translation(re2j, names.toList())
    }

    /** The characters that `ast`, a literal, a dot or a class, matches; `null` for any other tree. */
    fun characters(ast: Ast): CharSet? =
        when (ast) {
            is Ast.Literal -> literalSet(ast)
            Ast.Dot -> dotSet()
            is Ast.ClassPerl -> perlClass(ast)
            is Ast.ClassUnicode -> unicodeClass(ast)
            is Ast.ClassBracketed -> bracketed(ast)
            else -> null
        }

    private fun fail(message: String): Nothing = throw RegexSyntaxException(pattern, message)

    private fun untranslatable(what: String): Nothing =
        throw RegexSyntaxException(pattern, "$what has no equivalent in RE2/J", PatternErrorKind.LIMIT)

    private fun emit(ast: Ast): String =
        when (ast) {
            Ast.Empty -> ""
            is Ast.SetFlags -> {
                flags = flags.with(ast.flags)
                ""
            }
            is Ast.Literal -> literal(ast)
            Ast.Dot -> dot()
            is Ast.Assertion -> assertion(ast.kind)
            is Ast.ClassPerl -> classString(perlClass(ast))
            is Ast.ClassUnicode -> classString(unicodeClass(ast))
            is Ast.ClassBracketed -> classString(bracketed(ast))
            is Ast.Repetition -> repetition(ast)
            is Ast.Group -> group(ast)
            is Ast.Alternation -> ast.asts.joinToString("|", "(?:", ")") { emit(it) }
            is Ast.Concat -> ast.asts.joinToString("") { emit(it) }
        }

    private fun literal(literal: Ast.Literal): String {
        val set = literalSet(literal)
        val c = set.ranges[0]
        return if (set == CharSet.range(c, c)) escape(c) else classString(set)
    }

    private fun literalSet(literal: Ast.Literal): CharSet {
        val c = scalar(literal) ?: fail("pattern can match invalid UTF-8")
        val set = CharSet.range(c, c)
        return when {
            !flags.caseInsensitive -> set
            flags.unicode -> set.caseFold()
            else -> set.asciiCaseFold()
        }
    }

    private fun dotSet(): CharSet {
        if (!flags.unicode) fail("pattern can match invalid UTF-8")
        val excluded =
            when {
                flags.dotMatchesNewLine -> CharSet.EMPTY
                flags.crlf -> CharSet.of(intArrayOf('\n'.code, '\n'.code, '\r'.code, '\r'.code))
                else -> CharSet.range('\n'.code, '\n'.code)
            }
        return excluded.negate(MAX_UNICODE)
    }

    /** `ast_literal_to_scalar`: a `\xHH` escape above 0x7F outside Unicode mode is a byte, which UTF-8 forbids. */
    private fun scalar(literal: Ast.Literal): Int? {
        if (flags.unicode || !literal.hexByte || literal.c > MAX_BYTE) return literal.c
        return if (literal.c <= 0x7F) literal.c else null
    }

    private fun dot(): String {
        if (!flags.unicode) fail("pattern can match invalid UTF-8")
        return when {
            flags.dotMatchesNewLine -> "(?s:.)"
            flags.crlf -> "[^\\x{A}\\x{D}]"
            else -> "[^\\x{A}]"
        }
    }

    private fun assertion(kind: AssertionKind): String =
        when (kind) {
            AssertionKind.START_LINE ->
                when {
                    !flags.multiLine -> "\\A"
                    flags.crlf -> untranslatable("a multi-line `^` with the `R` flag")
                    else -> "(?m:^)"
                }
            AssertionKind.END_LINE ->
                when {
                    !flags.multiLine -> "\\z"
                    flags.crlf -> untranslatable("a multi-line `\$` with the `R` flag")
                    else -> "(?m:$)"
                }
            AssertionKind.START_TEXT -> "\\A"
            AssertionKind.END_TEXT -> "\\z"
            AssertionKind.WORD_BOUNDARY ->
                if (flags.unicode) untranslatable("a Unicode word boundary `\\b`; use `(?-u:\\b)`") else "\\b"
            AssertionKind.NOT_WORD_BOUNDARY ->
                if (flags.unicode) untranslatable("a Unicode word boundary `\\B`; use `(?-u:\\B)`") else "\\B"
            else -> untranslatable("a start or end word boundary")
        }

    private fun repetition(repetition: Ast.Repetition): String {
        val sub = emit(repetition.ast)
        val greedy = if (flags.swapGreed) !repetition.greedy else repetition.greedy
        val min = repetition.min.toLong() and 0xFFFF_FFFFL
        val max = repetition.max?.let { it.toLong() and 0xFFFF_FFFFL }
        val op =
            when {
                min == 0L && max == null -> "*"
                min == 1L && max == null -> "+"
                min == 0L && max == 1L -> "?"
                else -> {
                    if (min > RE2J_MAX_REPEAT || (max != null && max > RE2J_MAX_REPEAT)) {
                        untranslatable("a repetition count above $RE2J_MAX_REPEAT")
                    }
                    if (max == null) "{$min,}" else if (max == min) "{$min}" else "{$min,$max}"
                }
            }
        return "(?:$sub)$op" + if (greedy) "" else "?"
    }

    private fun group(group: Ast.Group): String {
        val old = flags
        val kind = group.kind
        if (kind is Ast.GroupKind.NonCapturing) flags = flags.with(kind.flags)
        if (kind is Ast.GroupKind.Capture) {
            while (names.size <= kind.index) names.add(null)
            names[kind.index] = kind.name
        }
        val sub = emit(group.ast)
        flags = old
        return if (kind is Ast.GroupKind.Capture) "($sub)" else "(?:$sub)"
    }

    private fun perlClass(cls: Ast.ClassPerl): CharSet {
        if (flags.unicode) {
            val set =
                when (cls.kind) {
                    PerlKind.DIGIT -> UnicodeClasses.perlDigit()
                    PerlKind.SPACE -> UnicodeClasses.perlSpace()
                    PerlKind.WORD -> UnicodeClasses.perlWord()
                }
            return if (cls.negated) set.negate(MAX_UNICODE) else set
        }
        val ascii =
            when (cls.kind) {
                PerlKind.DIGIT -> AsciiKind.DIGIT
                PerlKind.SPACE -> AsciiKind.SPACE
                PerlKind.WORD -> AsciiKind.WORD
            }
        val set = CharSet.of(ascii.ranges).let { if (cls.negated) it.negate(MAX_BYTE) else it }
        if (!set.isAscii) fail("pattern can match invalid UTF-8")
        return set
    }

    private fun unicodeClass(cls: Ast.ClassUnicode): CharSet {
        if (!flags.unicode) fail("Unicode classes are not allowed when Unicode mode is off")
        val set =
            try {
                UnicodeClasses.resolve(cls.query)
            } catch (e: UnicodeClassException) {
                fail(e.message ?: "invalid Unicode class")
            }
        return foldAndNegate(set, cls.negated)
    }

    private fun bracketed(cls: Ast.ClassBracketed): CharSet = foldAndNegate(classSet(cls.set), cls.negated)

    private fun foldAndNegate(
        set: CharSet,
        negated: Boolean,
    ): CharSet {
        if (flags.unicode) {
            val folded = if (flags.caseInsensitive) set.caseFold() else set
            return if (negated) folded.negate(MAX_UNICODE) else folded
        }
        val folded = if (flags.caseInsensitive) set.asciiCaseFold() else set
        val result = if (negated) folded.negate(MAX_BYTE) else folded
        if (!result.isAscii) fail("pattern can match invalid UTF-8")
        return result
    }

    private fun classSet(set: ClassSet): CharSet =
        when (set) {
            is ClassSet.Item -> classItem(set.item)
            is ClassSet.BinaryOp -> {
                var lhs = classSet(set.lhs)
                var rhs = classSet(set.rhs)
                if (flags.caseInsensitive) {
                    lhs = if (flags.unicode) lhs.caseFold() else lhs.asciiCaseFold()
                    rhs = if (flags.unicode) rhs.caseFold() else rhs.asciiCaseFold()
                }
                when (set.kind) {
                    ClassSetOp.INTERSECTION -> lhs.intersect(rhs)
                    ClassSetOp.DIFFERENCE -> lhs.difference(rhs)
                    ClassSetOp.SYMMETRIC_DIFFERENCE -> lhs.symmetricDifference(rhs)
                }
            }
        }

    private fun classItem(item: ClassSetItem): CharSet =
        when (item) {
            ClassSetItem.Empty -> CharSet.EMPTY
            is ClassSetItem.Literal -> classLiteral(item.literal).let { CharSet.range(it, it) }
            is ClassSetItem.Range -> CharSet.range(classLiteral(item.start), classLiteral(item.end))
            is ClassSetItem.Ascii -> foldAndNegate(CharSet.of(item.kind.ranges), item.negated)
            is ClassSetItem.Unicode -> unicodeClass(item.cls)
            is ClassSetItem.Perl -> perlClass(item.cls)
            is ClassSetItem.Bracketed -> bracketed(item.cls)
            is ClassSetItem.Union -> item.items.fold(CharSet.EMPTY) { set, next -> set.union(classItem(next)) }
        }

    /** `class_literal_byte` outside Unicode mode: only ASCII. */
    private fun classLiteral(literal: Ast.Literal): Int {
        if (flags.unicode) return literal.c
        val c = scalar(literal) ?: fail("pattern can match invalid UTF-8")
        if (c > 0x7F) fail("Unicode literals are not allowed in a class when Unicode mode is off")
        return c
    }

    private fun classString(set: CharSet): String {
        if (set.isEmpty) return "[^\\x{0}-\\x{10FFFF}]"
        val out = StringBuilder("[")
        for (i in set.ranges.indices step 2) {
            out.append(hex(set.ranges[i]))
            if (set.ranges[i + 1] != set.ranges[i]) out.append('-').append(hex(set.ranges[i + 1]))
        }
        return out.append(']').toString()
    }

    private fun escape(c: Int): String =
        if (c in 'a'.code..'z'.code || c in 'A'.code..'Z'.code || c in '0'.code..'9'.code) {
            c.toChar().toString()
        } else {
            hex(c)
        }

    private fun hex(c: Int): String = "\\x{" + Integer.toHexString(c).uppercase() + "}"
}
