package io.github.charminggroot.moldette.config

import org.snakeyaml.engine.v2.api.LoadSettings
import org.snakeyaml.engine.v2.events.AliasEvent
import org.snakeyaml.engine.v2.events.CollectionEndEvent
import org.snakeyaml.engine.v2.events.DocumentStartEvent
import org.snakeyaml.engine.v2.events.Event
import org.snakeyaml.engine.v2.events.MappingStartEvent
import org.snakeyaml.engine.v2.events.NodeEvent
import org.snakeyaml.engine.v2.events.ScalarEvent
import org.snakeyaml.engine.v2.events.SequenceStartEvent
import org.snakeyaml.engine.v2.events.StreamEndEvent
import org.snakeyaml.engine.v2.exceptions.Mark
import org.snakeyaml.engine.v2.exceptions.MarkedYamlEngineException
import org.snakeyaml.engine.v2.exceptions.YamlEngineException
import org.snakeyaml.engine.v2.parser.ParserImpl
import org.snakeyaml.engine.v2.scanner.StreamReader

private val SETTINGS: LoadSettings =
    LoadSettings
        .builder()
        .setCodePointLimit(Int.MAX_VALUE)
        .setUseMarks(true)
        .build()

internal fun readYaml(text: String): Node {
    val bom = text.startsWith('\uFEFF')
    val builder = YamlBuilder(if (bom) text.substring(1) else text, bom)
    val parser = ParserImpl(SETTINGS, StreamReader(SETTINGS, builder.text))
    while (true) {
        val event = builder.next(parser)
        if (event is StreamEndEvent) {
            return builder.root ?: throw LoadException(
                LoadErrorKind.TypeMismatch(ValueKind.MAP),
                "",
                builder.contentPosition(event),
            )
        }
        try {
            builder.push(event)
        } catch (err: LoadException) {
            // yaml-rust2 scans one token past a node in a flow collection; see #158.
            if (builder.inFlow) builder.lookAhead(parser)
            throw err
        }
    }
}

private sealed interface Frame {
    val position: Position
    val isFlow: Boolean

    class Sequence(
        override val position: Position,
        override val isFlow: Boolean,
    ) : Frame {
        val items = ArrayList<Node>()
    }

    class Map(
        override val position: Position,
        override val isFlow: Boolean,
    ) : Frame {
        val entries = ArrayList<Entry>()
        var key: Key? = null
    }
}

// snakeyaml-engine skips a byte order mark that yaml-rust2 reads as part of the first scalar; see #158.
private class YamlBuilder(
    val text: String,
    private val bom: Boolean,
) {
    private val hasSurrogates = text.any(Char::isSurrogate)
    private val stack = ArrayList<Frame>()
    var root: Node? = null
    private var documents = 0
    val inFlow: Boolean get() = stack.any { it.isFlow }

    fun next(parser: ParserImpl): Event =
        try {
            parser.next()
        } catch (err: YamlEngineException) {
            throw syntax(err)
        }

    fun lookAhead(parser: ParserImpl) {
        try {
            parser.next()
        } catch (err: YamlEngineException) {
            val mark = mark(err)
            if (mark == null || !atEnd(mark)) throw syntax(err)
        }
    }

    private fun mark(err: YamlEngineException): Mark? =
        (err as? MarkedYamlEngineException)?.let { it.problemMark.or { it.contextMark }.orElse(null) }

    private fun syntax(err: YamlEngineException): LoadException {
        val detail =
            if (err is MarkedYamlEngineException) listOfNotNull(err.context, err.problem).joinToString(", ") else err.message.orEmpty()
        val position = mark(err)?.let { adjusted(Position(it.line + 1, it.column + 1)) }
        return LoadException(LoadErrorKind.Syntax(detail), path(), position)
    }

    private fun atEnd(mark: Mark): Boolean =
        text.substring(charOffset(mark.index)).lines().all { it.isBlank() || it.trimStart().startsWith('#') }

    private fun adjusted(position: Position): Position =
        if (bom && position.line == 1 && position.column > 1) Position(1, position.column + 1) else position

    fun push(event: Event) {
        when (event) {
            is DocumentStartEvent -> {
                documents++
                if (documents > 1) throw error(LoadErrorKind.MultipleDocuments, contentPosition(event))
            }
            is AliasEvent ->
                throw error(LoadErrorKind.Syntax("while parsing node, found unknown anchor"), contentPosition(event))
            is ScalarEvent -> {
                val position = emptyFlowValuePosition(event) ?: contentPosition(event)
                rejectAnchorAndTag(event, event.tag.isPresent, position)
                val value = if (bom && position == Position(1, 1)) "\uFEFF" + event.value else event.value
                val top = stack.lastOrNull()
                if (top is Frame.Map && top.key == null) {
                    top.key = Key(value, position)
                    return
                }
                complete(Node(scalar(value, event.isPlain), position))
            }
            is SequenceStartEvent -> {
                val position = contentPosition(event)
                open(event, event.tag.isPresent, position)
                stack.add(Frame.Sequence(position, event.isFlow))
            }
            is MappingStartEvent -> {
                val position = contentPosition(event)
                open(event, event.tag.isPresent, position)
                stack.add(Frame.Map(position, event.isFlow))
            }
            is CollectionEndEvent -> {
                val node =
                    when (val frame = stack.removeLastOrNull() ?: return) {
                        is Frame.Sequence -> Node(NodeValue.Sequence(frame.items), frame.position)
                        is Frame.Map -> Node(NodeValue.Map(frame.entries), frame.position)
                    }
                complete(node)
            }
            else -> {}
        }
    }

    private fun open(
        event: NodeEvent,
        tagged: Boolean,
        position: Position,
    ) {
        rejectAnchorAndTag(event, tagged, position)
        val top = stack.lastOrNull()
        if (top is Frame.Map && top.key == null) throw error(LoadErrorKind.NonScalarKey, position)
        if (stack.size >= MAX_DEPTH) throw error(LoadErrorKind.NestingTooDeep, position)
    }

    private fun rejectAnchorAndTag(
        event: NodeEvent,
        tagged: Boolean,
        position: Position,
    ) {
        if (event.anchor.isPresent) throw error(LoadErrorKind.AnchorOrAlias, position)
        if (tagged) throw error(LoadErrorKind.Tag, position)
    }

    private fun complete(node: Node) {
        when (val top = stack.lastOrNull()) {
            is Frame.Sequence -> top.items.add(node)
            is Frame.Map -> {
                val key = top.key ?: return
                top.entries.add(Entry(key, node))
                top.key = null
            }
            null -> root = node
        }
    }

    fun path(): String {
        var path = ""
        for (frame in stack) {
            path =
                when (frame) {
                    is Frame.Sequence -> indexPath(path, frame.items.size)
                    is Frame.Map -> frame.key?.let { keyPath(path, it.text) } ?: path
                }
        }
        return path
    }

    private fun error(
        kind: LoadErrorKind,
        position: Position,
    ): LoadException = LoadException(kind, path(), position)

    private fun emptyFlowValuePosition(event: ScalarEvent): Position? {
        val top = stack.lastOrNull()
        if (top !is Frame.Map || !top.isFlow || top.key == null || !event.isPlain || event.value.isNotEmpty()) return null
        val mark = event.startMark.orElse(null) ?: return null
        val i = charOffset(mark.index)
        return if (i > 0 && text[i - 1] == ':' && mark.column > 0) adjusted(Position(mark.line + 1, mark.column)) else null
    }

    // Where yaml-rust2 places the event, which snakeyaml-engine marks elsewhere; see #158.
    fun contentPosition(event: Event): Position {
        val mark = event.startMark.orElse(null) ?: return Position(1, 1)
        val scan = Scan(charOffset(mark.index), mark.line, mark.column)
        scan.skipBlank(properties = event is NodeEvent)
        when {
            event is MappingStartEvent && scan.char() != '{' -> scan.toValueIndicator()
            event is ScalarEvent && (event.isLiteral || event.isFolded) -> scan.toBlockContent()
            event is ScalarEvent && event.isPlain && event.value.isEmpty() && isItemOfBlock(scan) -> scan.toNextItem()
        }
        return adjusted(scan.position())
    }

    /** Whether `scan` is at the `-` of the next item of the innermost sequence, which is a block. */
    private fun isItemOfBlock(scan: Scan): Boolean {
        val top = stack.lastOrNull()
        return top is Frame.Sequence && !top.isFlow && top.position.column == scan.position().column && scan.char() == '-'
    }

    private inner class Scan(
        var i: Int,
        var line: Int,
        var column: Int,
    ) {
        fun char(): Char? = text.getOrNull(i)

        fun position(): Position = Position(line + 1, column + 1)

        fun advance() {
            val c = text[i]
            if (c == '\n' || c == '\r') {
                i += if (c == '\r' && i + 1 < text.length && text[i + 1] == '\n') 2 else 1
                line++
                column = 0
            } else {
                i += Character.charCount(text.codePointAt(i))
                column++
            }
        }

        fun skipBlank(properties: Boolean) {
            var afterSpace = true
            while (i < text.length) {
                val c = text[i]
                when {
                    c.isYamlSpace() -> afterSpace = true
                    c == '#' && afterSpace -> {
                        while (i < text.length && text[i] != '\n' && text[i] != '\r') advance()
                        continue
                    }
                    (c == '&' || c == '!') && afterSpace && properties -> {
                        while (i < text.length && !text[i].isYamlSpace()) advance()
                        continue
                    }
                    else -> return
                }
                advance()
            }
        }

        fun toValueIndicator() {
            when (char()) {
                '?' -> return
                '"', '\'' -> skipQuoted()
                else ->
                    while (i < text.length && !(text[i] == ':' && endsPlain(i + 1))) {
                        if (text[i] == '\n' || text[i] == '\r') return
                        advance()
                    }
            }
            while (char() == ' ' || char() == '\t') advance()
        }

        private fun endsPlain(next: Int): Boolean = next >= text.length || text[next].isYamlSpace() || text[next] in ",[]{}"

        private fun skipQuoted() {
            val quote = text[i]
            advance()
            while (i < text.length) {
                val c = text[i]
                when {
                    quote == '"' && c == '\\' && i + 1 < text.length -> {
                        advance()
                        advance()
                        continue
                    }
                    quote == '\'' && c == '\'' && text.getOrNull(i + 1) == '\'' -> {
                        advance()
                        advance()
                        continue
                    }
                    c == quote -> {
                        advance()
                        return
                    }
                }
                advance()
            }
        }

        fun toNextItem() {
            advance()
            while (char() == ' ' || char() == '\t') advance()
            if (char() == '#') while (i < text.length && text[i] != '\n' && text[i] != '\r') advance()
        }

        fun toBlockContent() {
            val indicator = Triple(i, line, column)
            while (i < text.length && text[i] != '\n' && text[i] != '\r') advance()
            while (i < text.length) {
                val c = text[i]
                if (c != ' ' && c != '\n' && c != '\r') return
                advance()
            }
            i = indicator.first
            line = indicator.second
            column = indicator.third
        }
    }

    private fun charOffset(codePoints: Int): Int =
        if (hasSurrogates) {
            text.offsetByCodePoints(0, minOf(codePoints, text.codePointCount(0, text.length)))
        } else {
            minOf(codePoints, text.length)
        }
}

private fun Char.isYamlSpace(): Boolean = this == ' ' || this == '\t' || this == '\n' || this == '\r'

private fun scalar(
    text: String,
    plain: Boolean,
): NodeValue =
    when {
        plain && text in setOf("", "~", "null", "Null", "NULL") -> NodeValue.Null
        plain -> NodeValue.Plain(text)
        else -> NodeValue.Text(text)
    }
