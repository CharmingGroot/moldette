package io.github.charminggroot.moldette.regex

import io.github.charminggroot.moldette.core.PatternErrorKind

// A port of `regex_syntax::ast::parse` with the defaults of the `regex`
// crate: nest limit 250, no octal escapes, no empty minimum in `{,n}`.

private const val NEST_LIMIT = 250

internal class Parser(
    private val pattern: String,
    private var ignoreWhitespace: Boolean = false,
) {
    private val chars: IntArray = pattern.codePoints().toArray()
    private var pos = 0
    private var captureIndex = 0
    private val captureNames = HashSet<String>()
    private val stackGroup = ArrayList<GroupState>()
    private val stackClass = ArrayList<ClassState>()

    private sealed interface GroupState {
        class Group(val concat: MutableList<Ast>, val group: Ast.Group, val ignoreWhitespace: Boolean) : GroupState

        class Alternation(val asts: MutableList<Ast>) : GroupState
    }

    private sealed interface ClassState {
        class Open(val union: MutableList<ClassSetItem>, val set: Ast.ClassBracketed) : ClassState

        class Op(val kind: ClassSetOp, val lhs: ClassSet) : ClassState
    }

    private sealed interface Primitive {
        class Literal(val literal: Ast.Literal) : Primitive

        class Assertion(val assertion: Ast.Assertion) : Primitive

        data object Dot : Primitive

        class Perl(val cls: Ast.ClassPerl) : Primitive

        class Unicode(val cls: Ast.ClassUnicode) : Primitive

        fun toAst(): Ast =
            when (this) {
                is Literal -> literal
                is Assertion -> assertion
                Dot -> Ast.Dot
                is Perl -> cls
                is Unicode -> cls
            }
    }

    fun parse(): Ast {
        for (c in chars) {
            if (c in 0xD800..0xDFFF) fail("the pattern is not valid UTF-8")
        }
        var concat = ArrayList<Ast>()
        while (true) {
            bumpSpace()
            if (isEof()) break
            when (char()) {
                '('.code -> concat = pushGroup(concat)
                ')'.code -> concat = popGroup(concat)
                '|'.code -> concat = pushAlternate(concat)
                '['.code -> concat.add(parseSetClass())
                '?'.code -> concat = parseUncountedRepetition(concat, 0, 1)
                '*'.code -> concat = parseUncountedRepetition(concat, 0, null)
                '+'.code -> concat = parseUncountedRepetition(concat, 1, null)
                '{'.code -> concat = parseCountedRepetition(concat)
                else -> concat.add(parsePrimitive().toAst())
            }
        }
        val ast = popGroupEnd(concat)
        checkNesting(ast, 0)
        if (hasNestedRepetition(ast)) fail("a repetition of a repetition needs a group", PatternErrorKind.NESTED_REPETITION)
        return ast
    }

    private fun hasNestedRepetition(ast: Ast): Boolean =
        when (ast) {
            is Ast.Repetition -> ast.ast is Ast.Repetition || hasNestedRepetition(ast.ast)
            is Ast.Group -> hasNestedRepetition(ast.ast)
            is Ast.Alternation -> ast.asts.any(::hasNestedRepetition)
            is Ast.Concat -> ast.asts.any(::hasNestedRepetition)
            else -> false
        }

    private fun fail(
        message: String,
        kind: PatternErrorKind = PatternErrorKind.SYNTAX,
    ): Nothing = throw RegexSyntaxException(pattern, message, kind)

    private fun isEof(): Boolean = pos == chars.size

    private fun char(): Int = chars[pos]

    private fun bump(): Boolean {
        if (isEof()) return false
        pos++
        return !isEof()
    }

    private fun bumpIf(prefix: String): Boolean {
        val wanted = prefix.codePoints().toArray()
        if (pos + wanted.size > chars.size) return false
        for (i in wanted.indices) {
            if (chars[pos + i] != wanted[i]) return false
        }
        pos += wanted.size
        return true
    }

    private fun isLookaroundPrefix(): Boolean = bumpIf("?=") || bumpIf("?!") || bumpIf("?<=") || bumpIf("?<!")

    private fun bumpAndBumpSpace(): Boolean {
        if (!bump()) return false
        bumpSpace()
        return !isEof()
    }

    private fun bumpSpace() {
        if (!ignoreWhitespace) return
        while (!isEof()) {
            if (isRustWhitespace(char())) {
                bump()
            } else if (char() == '#'.code) {
                bump()
                while (!isEof()) {
                    val c = char()
                    bump()
                    if (c == '\n'.code) break
                }
            } else {
                break
            }
        }
    }

    private fun peek(): Int? = if (isEof() || pos + 1 >= chars.size) null else chars[pos + 1]

    private fun peekSpace(): Int? {
        if (!ignoreWhitespace) return peek()
        if (isEof()) return null
        // Mirrors `ParserI::peek_space`: a `#` is skipped, any other
        // character that is not whitespace is returned, and without one the
        // next character is returned.
        var inComment = false
        for (i in pos + 1..<chars.size) {
            val c = chars[i]
            if (isRustWhitespace(c)) continue
            if (!inComment && c == '#'.code) {
                inComment = true
                continue
            }
            return c
        }
        return peek()
    }

    private fun nextCaptureIndex(): Int {
        captureIndex++
        return captureIndex
    }

    private fun pushAlternate(concat: MutableList<Ast>): ArrayList<Ast> {
        pushOrAddAlternation(concat)
        bump()
        return ArrayList()
    }

    private fun pushOrAddAlternation(concat: MutableList<Ast>) {
        val top = stackGroup.lastOrNull()
        if (top is GroupState.Alternation) {
            top.asts.add(concatAst(concat))
            return
        }
        stackGroup.add(GroupState.Alternation(mutableListOf(concatAst(concat))))
    }

    private fun pushGroup(concat: ArrayList<Ast>): ArrayList<Ast> {
        val parsed = parseGroup()
        if (parsed is Ast.SetFlags) {
            parsed.flags.state(Flag.IGNORE_WHITESPACE)?.let { ignoreWhitespace = it }
            concat.add(parsed)
            return concat
        }
        val group = parsed as Ast.Group
        val old = ignoreWhitespace
        val new = (group.kind as? Ast.GroupKind.NonCapturing)?.flags?.state(Flag.IGNORE_WHITESPACE) ?: old
        stackGroup.add(GroupState.Group(concat, group, old))
        ignoreWhitespace = new
        return ArrayList()
    }

    private fun popGroup(groupConcat: MutableList<Ast>): ArrayList<Ast> {
        val top = stackGroup.removeLastOrNull() ?: fail("unopened group")
        val (state, alternation) =
            when (top) {
                is GroupState.Group -> top to null
                is GroupState.Alternation -> {
                    val group = stackGroup.removeLastOrNull() as? GroupState.Group ?: fail("unopened group")
                    group to top
                }
            }
        ignoreWhitespace = state.ignoreWhitespace
        bump()
        if (alternation != null) {
            alternation.asts.add(concatAst(groupConcat))
            state.group.ast = Ast.Alternation(alternation.asts)
        } else {
            state.group.ast = concatAst(groupConcat)
        }
        @Suppress("UNCHECKED_CAST")
        val prior = state.concat as ArrayList<Ast>
        prior.add(state.group)
        return prior
    }

    private fun popGroupEnd(concat: MutableList<Ast>): Ast {
        val ast =
            when (val top = stackGroup.removeLastOrNull()) {
                null -> concatAst(concat)
                is GroupState.Alternation -> {
                    top.asts.add(concatAst(concat))
                    Ast.Alternation(top.asts)
                }
                is GroupState.Group -> fail("unclosed group")
            }
        if (stackGroup.removeLastOrNull() != null) fail("unclosed group")
        return ast
    }

    private fun parseUncountedRepetition(
        concat: ArrayList<Ast>,
        min: Int,
        max: Int?,
    ): ArrayList<Ast> {
        val ast = concat.removeLastOrNull() ?: fail("repetition operator missing expression")
        if (ast == Ast.Empty || ast is Ast.SetFlags) fail("repetition operator missing expression")
        var greedy = true
        if (bump() && char() == '?'.code) {
            greedy = false
            bump()
        }
        concat.add(Ast.Repetition(min, max, greedy, ast))
        return concat
    }

    private fun parseCountedRepetition(concat: ArrayList<Ast>): ArrayList<Ast> {
        val ast = concat.removeLastOrNull() ?: fail("repetition operator missing expression")
        if (ast == Ast.Empty || ast is Ast.SetFlags) fail("repetition operator missing expression")
        if (!bumpAndBumpSpace()) fail("unclosed counted repetition")
        val countStart = runCatching { parseDecimal() }
        if (isEof()) fail("unclosed counted repetition")
        val min: Int
        val max: Int?
        if (char() == ','.code) {
            if (!bumpAndBumpSpace()) fail("unclosed counted repetition")
            if (char() != '}'.code) {
                min = countStart.getOrThrow()
                max = parseDecimal()
            } else {
                min = countStart.getOrThrow()
                max = null
            }
        } else {
            min = countStart.getOrThrow()
            max = min
        }
        if (isEof() || char() != '}'.code) fail("unclosed counted repetition")
        var greedy = true
        if (bumpAndBumpSpace() && char() == '?'.code) {
            greedy = false
            bump()
        }
        if (max != null && toUnsigned(min) > toUnsigned(max)) fail("invalid repetition range")
        concat.add(Ast.Repetition(min, max, greedy, ast))
        return concat
    }

    private fun toUnsigned(value: Int): Long = value.toLong() and 0xFFFF_FFFFL

    private fun parseGroup(): Ast {
        bump()
        bumpSpace()
        if (isLookaroundPrefix()) fail("look-around is not supported", PatternErrorKind.LOOK_AROUND)
        val innerStart = pos
        if (bumpIf("?P<") || bumpIf("?<")) {
            val index = nextCaptureIndex()
            val name = parseCaptureName()
            return Ast.Group(Ast.GroupKind.Capture(index, name))
        }
        if (bumpIf("?")) {
            if (isEof()) fail("unclosed group")
            val flags = parseFlags()
            val end = char()
            bump()
            if (end == ')'.code) {
                if (flags.items.isEmpty()) {
                    pos = innerStart
                    fail("repetition operator missing expression")
                }
                return Ast.SetFlags(flags)
            }
            return Ast.Group(Ast.GroupKind.NonCapturing(flags))
        }
        return Ast.Group(Ast.GroupKind.Capture(nextCaptureIndex(), null))
    }

    private fun parseCaptureName(): String {
        if (isEof()) fail("unexpected end of capture group name")
        val start = pos
        while (true) {
            if (char() == '>'.code) break
            if (!isCaptureChar(char(), pos == start)) fail("invalid capture group name")
            if (!bump()) break
        }
        val end = pos
        if (isEof()) fail("unexpected end of capture group name")
        bump()
        if (end == start) fail("empty capture group name")
        val name = String(chars, start, end - start)
        if (!captureNames.add(name)) fail("duplicate capture group name `$name`")
        return name
    }

    private fun isCaptureChar(
        c: Int,
        first: Boolean,
    ): Boolean =
        if (first) {
            c == '_'.code || isRustAlphabetic(c)
        } else {
            c == '_'.code || c == '.'.code || c == '['.code || c == ']'.code || isRustAlphanumeric(c)
        }

    private fun parseFlags(): Flags {
        val items = ArrayList<Flag?>()
        var lastWasNegation = false
        while (char() != ':'.code && char() != ')'.code) {
            if (char() == '-'.code) {
                lastWasNegation = true
                if (null in items) fail("repeated negation in flags")
                items.add(null)
            } else {
                lastWasNegation = false
                val flag = parseFlag()
                if (flag in items) fail("duplicate flag")
                items.add(flag)
            }
            if (!bump()) fail("unexpected end of flags")
        }
        if (lastWasNegation) fail("dangling negation in flags")
        return Flags(items)
    }

    private fun parseFlag(): Flag =
        when (char()) {
            'i'.code -> Flag.CASE_INSENSITIVE
            'm'.code -> Flag.MULTI_LINE
            's'.code -> Flag.DOT_MATCHES_NEW_LINE
            'U'.code -> Flag.SWAP_GREED
            'u'.code -> Flag.UNICODE
            'R'.code -> Flag.CRLF
            'x'.code -> Flag.IGNORE_WHITESPACE
            '>'.code -> fail("unrecognized flag", PatternErrorKind.ATOMIC_GROUP)
            else -> fail("unrecognized flag")
        }

    private fun parsePrimitive(): Primitive =
        when (char()) {
            '\\'.code -> parseEscape()
            '.'.code -> {
                bump()
                Primitive.Dot
            }
            '^'.code -> {
                bump()
                Primitive.Assertion(Ast.Assertion(AssertionKind.START_LINE))
            }
            '$'.code -> {
                bump()
                Primitive.Assertion(Ast.Assertion(AssertionKind.END_LINE))
            }
            else -> {
                val c = char()
                bump()
                Primitive.Literal(Ast.Literal(c))
            }
        }

    private fun parseEscape(): Primitive {
        if (!bump()) fail("incomplete escape sequence")
        val c = char()
        when (c) {
            in '0'.code..'9'.code -> fail("backreferences are not supported", PatternErrorKind.BACKREFERENCE)
            'x'.code, 'u'.code, 'U'.code -> return Primitive.Literal(parseHex())
            'p'.code, 'P'.code -> return Primitive.Unicode(parseUnicodeClass())
            'd'.code, 's'.code, 'w'.code, 'D'.code, 'S'.code, 'W'.code -> return Primitive.Perl(parsePerlClass())
        }
        bump()
        if (isMetaCharacter(c) || isEscapeableCharacter(c)) return Primitive.Literal(Ast.Literal(c))
        return when (c) {
            'a'.code -> Primitive.Literal(Ast.Literal(0x07))
            'f'.code -> Primitive.Literal(Ast.Literal(0x0C))
            't'.code -> Primitive.Literal(Ast.Literal('\t'.code))
            'n'.code -> Primitive.Literal(Ast.Literal('\n'.code))
            'r'.code -> Primitive.Literal(Ast.Literal('\r'.code))
            'v'.code -> Primitive.Literal(Ast.Literal(0x0B))
            'A'.code -> Primitive.Assertion(Ast.Assertion(AssertionKind.START_TEXT))
            'z'.code -> Primitive.Assertion(Ast.Assertion(AssertionKind.END_TEXT))
            'b'.code -> {
                var kind = AssertionKind.WORD_BOUNDARY
                if (!isEof() && char() == '{'.code) {
                    maybeParseSpecialWordBoundary()?.let { kind = it }
                }
                Primitive.Assertion(Ast.Assertion(kind))
            }
            'B'.code -> Primitive.Assertion(Ast.Assertion(AssertionKind.NOT_WORD_BOUNDARY))
            '<'.code -> Primitive.Assertion(Ast.Assertion(AssertionKind.WORD_BOUNDARY_START_ANGLE))
            '>'.code -> Primitive.Assertion(Ast.Assertion(AssertionKind.WORD_BOUNDARY_END_ANGLE))
            else -> {
                if (isBackreference(c)) fail("backreferences are not supported", PatternErrorKind.BACKREFERENCE)
                fail("unrecognized escape sequence")
            }
        }
    }

    private fun isBackreference(escape: Int): Boolean =
        !isEof() &&
            when (escape) {
                'k'.code -> char() == '<'.code || char() == '\''.code || char() == '{'.code
                'g'.code -> char() in '0'.code..'9'.code
                else -> false
            }

    private fun maybeParseSpecialWordBoundary(): AssertionKind? {
        fun valid(c: Int) = c in 'A'.code..'Z'.code || c in 'a'.code..'z'.code || c == '-'.code
        val start = pos
        if (!bumpAndBumpSpace()) fail("unexpected end of special word boundary or repetition")
        if (!valid(char())) {
            pos = start
            return null
        }
        val scratch = StringBuilder()
        while (!isEof() && valid(char())) {
            scratch.appendCodePoint(char())
            bumpAndBumpSpace()
        }
        if (isEof() || char() != '}'.code) fail("unclosed special word boundary")
        bump()
        return when (scratch.toString()) {
            "start" -> AssertionKind.WORD_BOUNDARY_START
            "end" -> AssertionKind.WORD_BOUNDARY_END
            "start-half" -> AssertionKind.WORD_BOUNDARY_START_HALF
            "end-half" -> AssertionKind.WORD_BOUNDARY_END_HALF
            else -> fail("unrecognized special word boundary")
        }
    }

    private fun parseHex(): Ast.Literal {
        val digits =
            when (char()) {
                'x'.code -> 2
                'u'.code -> 4
                else -> 8
            }
        if (!bumpAndBumpSpace()) fail("incomplete escape sequence")
        return if (char() == '{'.code) parseHexBrace() else parseHexDigits(digits)
    }

    private fun parseHexDigits(digits: Int): Ast.Literal {
        val scratch = StringBuilder()
        for (i in 0..<digits) {
            if (i > 0 && !bumpAndBumpSpace()) fail("incomplete escape sequence")
            if (!isHex(char())) fail("invalid hexadecimal digit")
            scratch.appendCodePoint(char())
        }
        bumpAndBumpSpace()
        val value = scratch.toString().toLong(16)
        if (!isScalarValue(value)) fail("invalid Unicode scalar value")
        return Ast.Literal(value.toInt(), hexByte = digits == 2)
    }

    private fun parseHexBrace(): Ast.Literal {
        val scratch = StringBuilder()
        while (bumpAndBumpSpace() && char() != '}'.code) {
            if (!isHex(char())) fail("invalid hexadecimal digit")
            scratch.appendCodePoint(char())
        }
        if (isEof()) fail("incomplete escape sequence")
        bumpAndBumpSpace()
        if (scratch.isEmpty()) fail("empty hexadecimal literal")
        val value = scratch.toString().toBigInteger(16)
        if (value.bitLength() > 32 || !isScalarValue(value.toLong())) fail("invalid Unicode scalar value")
        return Ast.Literal(value.toInt())
    }

    private fun isScalarValue(value: Long): Boolean = value in 0..0x10FFFF && value !in 0xD800..0xDFFF

    private fun parseDecimal(): Int {
        val scratch = StringBuilder()
        while (!isEof() && isRustWhitespace(char())) bump()
        while (!isEof() && char() in '0'.code..'9'.code) {
            scratch.appendCodePoint(char())
            bumpAndBumpSpace()
        }
        while (!isEof() && isRustWhitespace(char())) bumpAndBumpSpace()
        if (scratch.isEmpty()) fail("repetition quantifier expects a valid decimal")
        val value = scratch.toString().toBigInteger()
        if (value.bitLength() > 32) fail("decimal literal is not a valid u32")
        return value.toLong().toInt()
    }

    private fun parseSetClass(): Ast.ClassBracketed {
        var union = ArrayList<ClassSetItem>()
        while (true) {
            bumpSpace()
            if (isEof()) fail("unclosed character class")
            when {
                char() == '['.code -> {
                    if (stackClass.isNotEmpty()) {
                        val ascii = maybeParseAsciiClass()
                        if (ascii != null) {
                            union.add(ascii)
                            continue
                        }
                    }
                    union = pushClassOpen(union)
                }
                char() == ']'.code -> {
                    when (val popped = popClass(union)) {
                        is ArrayList<*> -> {
                            @Suppress("UNCHECKED_CAST")
                            union = popped as ArrayList<ClassSetItem>
                        }
                        else -> return popped as Ast.ClassBracketed
                    }
                }
                char() == '&'.code && peek() == '&'.code -> {
                    bumpIf("&&")
                    union = pushClassOp(ClassSetOp.INTERSECTION, union)
                }
                char() == '-'.code && peek() == '-'.code -> {
                    bumpIf("--")
                    union = pushClassOp(ClassSetOp.DIFFERENCE, union)
                }
                char() == '~'.code && peek() == '~'.code -> {
                    bumpIf("~~")
                    union = pushClassOp(ClassSetOp.SYMMETRIC_DIFFERENCE, union)
                }
                else -> union.add(parseSetClassRange())
            }
        }
    }

    private fun parseSetClassRange(): ClassSetItem {
        val first = parseSetClassItem()
        bumpSpace()
        if (isEof()) fail("unclosed character class")
        if (char() != '-'.code || peekSpace() == ']'.code || peekSpace() == '-'.code) {
            return classSetItem(first)
        }
        if (!bumpAndBumpSpace()) fail("unclosed character class")
        val second = parseSetClassItem()
        val start = (first as? Primitive.Literal)?.literal ?: fail("invalid range boundary")
        val end = (second as? Primitive.Literal)?.literal ?: fail("invalid range boundary")
        if (start.c > end.c) fail("invalid character class range")
        return ClassSetItem.Range(start, end)
    }

    private fun classSetItem(primitive: Primitive): ClassSetItem =
        when (primitive) {
            is Primitive.Literal -> ClassSetItem.Literal(primitive.literal)
            is Primitive.Perl -> ClassSetItem.Perl(primitive.cls)
            is Primitive.Unicode -> ClassSetItem.Unicode(primitive.cls)
            else -> fail("invalid escape sequence in character class")
        }

    private fun parseSetClassItem(): Primitive {
        if (char() == '\\'.code) return parseEscape()
        val c = char()
        bump()
        return Primitive.Literal(Ast.Literal(c))
    }

    private fun parseSetClassOpen(): Pair<Ast.ClassBracketed, ArrayList<ClassSetItem>> {
        if (!bumpAndBumpSpace()) fail("unclosed character class")
        var negated = false
        if (char() == '^'.code) {
            if (!bumpAndBumpSpace()) fail("unclosed character class")
            negated = true
        }
        val union = ArrayList<ClassSetItem>()
        while (char() == '-'.code) {
            union.add(ClassSetItem.Literal(Ast.Literal('-'.code)))
            if (!bumpAndBumpSpace()) fail("unclosed character class")
        }
        if (union.isEmpty() && char() == ']'.code) {
            union.add(ClassSetItem.Literal(Ast.Literal(']'.code)))
            if (!bumpAndBumpSpace()) fail("unclosed character class")
        }
        return Ast.ClassBracketed(negated, ClassSet.Item(ClassSetItem.Union(emptyList()))) to union
    }

    private fun maybeParseAsciiClass(): ClassSetItem.Ascii? {
        val start = pos
        var negated = false
        if (!bump() || char() != ':'.code) {
            pos = start
            return null
        }
        if (!bump()) {
            pos = start
            return null
        }
        if (char() == '^'.code) {
            negated = true
            if (!bump()) {
                pos = start
                return null
            }
        }
        val nameStart = pos
        while (char() != ':'.code && bump()) {
            // Reads up to the closing `:`.
        }
        if (isEof()) {
            pos = start
            return null
        }
        val name = String(chars, nameStart, pos - nameStart)
        if (!bumpIf(":]")) {
            pos = start
            return null
        }
        val kind = AsciiKind.fromName(name)
        if (kind == null) {
            pos = start
            return null
        }
        return ClassSetItem.Ascii(kind, negated)
    }

    private fun pushClassOpen(parentUnion: ArrayList<ClassSetItem>): ArrayList<ClassSetItem> {
        val (set, union) = parseSetClassOpen()
        stackClass.add(ClassState.Open(parentUnion, set))
        return union
    }

    /** Returns the enclosing union, or the class when the outermost bracket closes. */
    private fun popClass(nestedUnion: ArrayList<ClassSetItem>): Any {
        val item = ClassSet.Item(unionItem(nestedUnion))
        val prevSet = popClassOp(item)
        val state = stackClass.removeLastOrNull() as? ClassState.Open ?: error("class stack")
        bump()
        state.set.set = prevSet
        if (stackClass.isEmpty()) return state.set
        @Suppress("UNCHECKED_CAST")
        val union = state.union as ArrayList<ClassSetItem>
        union.add(ClassSetItem.Bracketed(state.set))
        return union
    }

    private fun pushClassOp(
        kind: ClassSetOp,
        union: ArrayList<ClassSetItem>,
    ): ArrayList<ClassSetItem> {
        val lhs = popClassOp(ClassSet.Item(unionItem(union)))
        stackClass.add(ClassState.Op(kind, lhs))
        return ArrayList()
    }

    private fun popClassOp(rhs: ClassSet): ClassSet {
        val top = stackClass.lastOrNull()
        if (top !is ClassState.Op) return rhs
        stackClass.removeLast()
        return ClassSet.BinaryOp(top.kind, top.lhs, rhs)
    }

    private fun parseUnicodeClass(): Ast.ClassUnicode {
        val negated = char() == 'P'.code
        if (!bumpAndBumpSpace()) fail("incomplete escape sequence")
        if (char() == '{'.code) {
            val scratch = StringBuilder()
            while (bumpAndBumpSpace() && char() != '}'.code) scratch.appendCodePoint(char())
            if (isEof()) fail("incomplete escape sequence")
            bump()
            val name = scratch.toString()
            val query =
                when {
                    "!=" in name -> {
                        val i = name.indexOf("!=")
                        return Ast.ClassUnicode(!negated, UnicodeQuery.NamedValue(name.substring(0, i), name.substring(i + 2)))
                    }
                    ':' in name -> {
                        val i = name.indexOf(':')
                        UnicodeQuery.NamedValue(name.substring(0, i), name.substring(i + 1))
                    }
                    '=' in name -> {
                        val i = name.indexOf('=')
                        UnicodeQuery.NamedValue(name.substring(0, i), name.substring(i + 1))
                    }
                    else -> UnicodeQuery.Named(name)
                }
            return Ast.ClassUnicode(negated, query)
        }
        val c = char()
        if (c == '\\'.code) fail("invalid Unicode character class")
        bumpAndBumpSpace()
        return Ast.ClassUnicode(negated, UnicodeQuery.OneLetter(c))
    }

    private fun parsePerlClass(): Ast.ClassPerl {
        val c = char()
        bump()
        return when (c) {
            'd'.code -> Ast.ClassPerl(PerlKind.DIGIT, false)
            'D'.code -> Ast.ClassPerl(PerlKind.DIGIT, true)
            's'.code -> Ast.ClassPerl(PerlKind.SPACE, false)
            'S'.code -> Ast.ClassPerl(PerlKind.SPACE, true)
            'w'.code -> Ast.ClassPerl(PerlKind.WORD, false)
            else -> Ast.ClassPerl(PerlKind.WORD, true)
        }
    }

    private fun checkNesting(
        ast: Ast,
        depth: Int,
    ) {
        when (ast) {
            is Ast.ClassBracketed -> checkSet(ast.set, increment(depth))
            is Ast.Repetition -> checkNesting(ast.ast, increment(depth))
            is Ast.Group -> checkNesting(ast.ast, increment(depth))
            is Ast.Alternation -> increment(depth).let { d -> ast.asts.forEach { checkNesting(it, d) } }
            is Ast.Concat -> increment(depth).let { d -> ast.asts.forEach { checkNesting(it, d) } }
            else -> {}
        }
    }

    private fun checkSet(
        set: ClassSet,
        depth: Int,
    ) {
        when (set) {
            is ClassSet.Item -> checkItem(set.item, depth)
            is ClassSet.BinaryOp -> {
                val d = increment(depth)
                checkSet(set.lhs, d)
                checkSet(set.rhs, d)
            }
        }
    }

    private fun checkItem(
        item: ClassSetItem,
        depth: Int,
    ) {
        when (item) {
            is ClassSetItem.Bracketed -> checkSet(item.cls.set, increment(depth))
            is ClassSetItem.Union -> increment(depth).let { d -> item.items.forEach { checkItem(it, d) } }
            else -> {}
        }
    }

    private fun increment(depth: Int): Int {
        if (depth + 1 > NEST_LIMIT) fail("exceeds the nest limit of $NEST_LIMIT")
        return depth + 1
    }

    private companion object {
        fun isHex(c: Int): Boolean = c in '0'.code..'9'.code || c in 'a'.code..'f'.code || c in 'A'.code..'F'.code

        fun isMetaCharacter(c: Int): Boolean = c.toChar() in "\\.+*?()|[]{}^$#&-~" && c < 0x80

        fun isEscapeableCharacter(c: Int): Boolean {
            if (isMetaCharacter(c)) return true
            if (c >= 0x80) return false
            return when (c) {
                in '0'.code..'9'.code, in 'A'.code..'Z'.code, in 'a'.code..'z'.code -> false
                '<'.code, '>'.code -> false
                else -> true
            }
        }
    }
}
