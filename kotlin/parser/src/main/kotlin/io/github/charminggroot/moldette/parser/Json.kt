package io.github.charminggroot.moldette.parser

import com.fasterxml.jackson.core.JacksonException
import com.fasterxml.jackson.core.JsonFactory
import com.fasterxml.jackson.core.JsonParser
import com.fasterxml.jackson.core.JsonToken
import com.fasterxml.jackson.core.StreamReadConstraints
import io.github.charminggroot.moldette.core.SpecException
import java.math.BigInteger

// JSON paths read as the Rust implementation reads them with serde_json:
// the record is one object, each value is taken as its JSON text, and a value
// with paths below it is read again from that text. serde_json sets no limit
// on nesting or on the length of numbers and strings when it takes a value
// as text, so neither does the factory here. See #158.

// Reads every element of an array; see #150.
private const val EVERY_ELEMENT = "-"

private val FACTORY: JsonFactory =
    JsonFactory
        .builder()
        .streamReadConstraints(
            StreamReadConstraints
                .builder()
                .maxNestingDepth(Int.MAX_VALUE)
                .maxNumberLength(Int.MAX_VALUE)
                .maxStringLength(Int.MAX_VALUE)
                .maxNameLength(Int.MAX_VALUE)
                .build(),
        ).build()

private class Node {
    val fields = ArrayList<Int>()
    val children = ArrayList<Child>()
    val listFields = ArrayList<Int>()

    fun child(token: String): Node =
        children.find { it.token == token }?.node ?: Child(token, arrayIndex(token), Node()).also { children.add(it) }.node

    fun element(index: BigInteger): Child? = children.find { it.index == index }
}

private class Child(
    val token: String,
    val index: BigInteger?,
    val node: Node,
)

internal class JsonPaths(
    pointers: List<String>,
) {
    private val root = Node()
    val lists: List<Boolean>

    init {
        val lists = ArrayList<Boolean>()
        for ((field, pointer) in pointers.withIndex()) {
            val tokens = referenceTokens(pointer) ?: throw SpecException.InvalidPath(pointer)
            val every = tokens.count { it == EVERY_ELEMENT }
            if (every > 1) throw SpecException.InvalidPath(pointer)
            var node = root
            for (token in tokens) {
                node = node.child(token)
                if (token == EVERY_ELEMENT) node.listFields.add(field)
            }
            node.fields.add(field)
            lists.add(every == 1)
        }
        this.lists = lists
    }

    fun find(
        raw: String,
        values: Array<String?>,
        items: Array<MutableList<String>?>,
    ) {
        Walk(values, items).document(raw, root)
        val document = raw.trim(' ', '\t', '\n', '\r')
        for (field in root.fields) {
            if (field < values.size) values[field] = document
        }
        for (i in values.indices) values[i] = values[i]?.let(::fieldValue)
        for (i in items.indices) {
            val list = items[i] ?: continue
            items[i] = list.mapNotNullTo(ArrayList(list.size), ::fieldValue)
        }
    }

    private class Walk(
        val texts: Array<String?>,
        val items: Array<MutableList<String>?>,
    ) {
        fun document(
            raw: String,
            root: Node,
        ) {
            read(raw) { parser ->
                if (parser.nextToken() != JsonToken.START_OBJECT) malformed("expected a JSON object")
                walkObject(parser, raw, root, false)
                if (parser.nextToken() != null) malformed("trailing characters")
            }
        }

        private fun read(
            text: String,
            body: (JsonParser) -> Unit,
        ) {
            try {
                FACTORY.createParser(text).use(body)
            } catch (e: JacksonException) {
                malformed(e.originalMessage ?: "invalid JSON")
            }
        }

        private fun walkObject(
            parser: JsonParser,
            text: String,
            node: Node,
            listing: Boolean,
        ) {
            while (parser.nextToken() == JsonToken.FIELD_NAME) {
                val key = parser.currentName()
                if (hasLoneSurrogate(key)) malformed("lone surrogate in an object key")
                val child = node.children.find { it.token == key }
                parser.nextToken()
                if (child == null) {
                    parser.skipChildren()
                } else {
                    take(child.node, rawValue(parser, text), listing)
                }
            }
        }

        private fun walkArray(
            parser: JsonParser,
            text: String,
            node: Node,
            listing: Boolean,
        ) {
            val every = node.children.find { it.token == EVERY_ELEMENT }
            if (every != null) {
                for (field in every.node.listFields) {
                    if (field < items.size && items[field] == null) items[field] = ArrayList()
                }
            }
            var index = BigInteger.ZERO
            while (parser.nextToken() != JsonToken.END_ARRAY) {
                val child = node.element(index)
                if (child == null && every == null) {
                    parser.skipChildren()
                } else {
                    val value = rawValue(parser, text)
                    if (child != null) take(child.node, value, listing)
                    if (every != null) take(every.node, value, true)
                }
                index += BigInteger.ONE
            }
        }

        /** The JSON text of the value at the current token. */
        private fun rawValue(
            parser: JsonParser,
            text: String,
        ): String {
            val start = parser.currentTokenLocation().charOffset.toInt()
            when (parser.currentToken()) {
                JsonToken.START_OBJECT, JsonToken.START_ARRAY -> parser.skipChildren()
                JsonToken.VALUE_STRING -> parser.finishToken()
                else -> {}
            }
            return text.substring(start, parser.currentLocation().charOffset.toInt())
        }

        private fun take(
            node: Node,
            value: String,
            listing: Boolean,
        ) {
            for (field in node.fields) {
                if (listing) {
                    if (field < items.size) (items[field] ?: ArrayList<String>().also { items[field] = it }).add(value)
                } else if (field < texts.size && texts[field] == null) {
                    texts[field] = value
                }
            }
            if (node.children.isEmpty()) return
            when (value.firstOrNull()) {
                '{' ->
                    read(value) { parser ->
                        parser.nextToken()
                        walkObject(parser, value, node, listing)
                    }
                '[' ->
                    read(value) { parser ->
                        parser.nextToken()
                        walkArray(parser, value, node, listing)
                    }
                else -> {}
            }
        }
    }
}

private fun referenceTokens(pointer: String): List<String>? {
    if (pointer.isEmpty()) return emptyList()
    if (!pointer.startsWith('/')) return null
    return pointer.substring(1).split('/').map { unescapeToken(it) ?: return null }
}

private fun unescapeToken(token: String): String? {
    val out = StringBuilder()
    var i = 0
    while (i < token.length) {
        val c = token[i++]
        if (c != '~') {
            out.append(c)
            continue
        }
        if (i >= token.length) return null
        when (token[i++]) {
            '0' -> out.append('~')
            '1' -> out.append('/')
            else -> return null
        }
    }
    return out.toString()
}

/** The text of a JSON value: the content of a string, `null` for `null`, and the JSON text of anything else. */
private fun fieldValue(text: String): String? {
    if (text.length >= 2 && text.startsWith('"') && text.endsWith('"')) {
        val content = text.substring(1, text.length - 1)
        return if ('\\' !in content) content else decodeString(content)
    }
    return if (text == "null") null else text
}

/** Decodes the escapes of a JSON string as serde_json does into a `String`, which has no lone surrogates. */
private fun decodeString(content: String): String {
    val out = StringBuilder(content.length)
    var i = 0
    while (i < content.length) {
        val c = content[i++]
        if (c != '\\') {
            out.append(c)
            continue
        }
        when (val e = content[i++]) {
            '"', '\\', '/' -> out.append(e)
            'b' -> out.append('\b')
            'f' -> out.append('\u000C')
            'n' -> out.append('\n')
            'r' -> out.append('\r')
            't' -> out.append('\t')
            else -> {
                val unit = content.substring(i, i + 4).toInt(16)
                i += 4
                when (unit) {
                    in 0xDC00..0xDFFF -> malformed("lone trailing surrogate in hex escape")
                    in 0xD800..0xDBFF -> {
                        if (!content.startsWith("\\u", i)) malformed("unexpected end of hex escape")
                        val low = content.substring(i + 2, i + 6).toInt(16)
                        if (low !in 0xDC00..0xDFFF) malformed("lone leading surrogate in hex escape")
                        i += 6
                        out.append(unit.toChar()).append(low.toChar())
                    }
                    else -> out.append(unit.toChar())
                }
            }
        }
    }
    return out.toString()
}

private fun hasLoneSurrogate(text: String): Boolean {
    var i = 0
    while (i < text.length) {
        val c = text[i]
        if (Character.isHighSurrogate(c) && i + 1 < text.length && Character.isLowSurrogate(text[i + 1])) {
            i += 2
            continue
        }
        if (Character.isSurrogate(c)) return true
        i++
    }
    return false
}
