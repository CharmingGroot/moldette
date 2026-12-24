package io.github.charminggroot.moldette.parser

import io.github.charminggroot.moldette.core.SpecException

private const val QUOTE = '"'.code
private const val BACKSLASH = '\\'.code

internal class KvKeys(
    private val pairDelimiter: Int,
    private val keyValueDelimiter: Int,
    private val valueEnd: ValueEnd,
    private val keys: List<String>,
) {
    private val pair = codePointText(pairDelimiter)

    init {
        if (isReserved(pairDelimiter)) throw SpecException.InvalidArgument("pair_delimiter", codePointText(pairDelimiter))
        if (isReserved(keyValueDelimiter) || keyValueDelimiter == pairDelimiter) {
            throw SpecException.InvalidArgument("key_value_delimiter", codePointText(keyValueDelimiter))
        }
        keys.find { it.isEmpty() || it.contains(pair) || it.contains(codePointText(keyValueDelimiter)) }?.let {
            throw SpecException.InvalidPath(it)
        }
    }

    private fun isReserved(delimiter: Int): Boolean = delimiter == QUOTE || delimiter == '\n'.code || delimiter == '\r'.code

    fun find(
        raw: String,
        values: Array<String?>,
    ) {
        val decided = BooleanArray(keys.size)
        var rest = withoutLineBreak(raw)
        while (true) {
            while (rest.startsWith(pair)) rest = rest.substring(pair.length)
            if (rest.isEmpty()) break
            val (key, value, next) = splitPair(rest)
            for (i in keys.indices) {
                if (!decided[i] && keys[i] == key) {
                    decided[i] = true
                    values[i] = value
                }
            }
            rest = next
        }
    }

    private fun splitPair(text: String): Triple<String, String?, String> {
        val (key, delimiter, after) = splitAtFirst(text, pairDelimiter, keyValueDelimiter) ?: return Triple(text, null, "")
        if (delimiter == pairDelimiter) return Triple(key, null, after)
        if (key.isEmpty()) malformed("pair has no key")
        if (!after.startsWith('"')) {
            if (valueEnd == ValueEnd.NEXT_KEY) {
                val (value, next) = splitAtNextKey(after)
                return Triple(key, value, next)
            }
            val at = after.indexOf(pair)
            return if (at < 0) Triple(key, after, "") else Triple(key, after.substring(0, at), after.substring(at + pair.length))
        }
        val (value, rest) = unquote(after.substring(1))
        if (rest.isEmpty()) return Triple(key, value, "")
        if (!rest.startsWith(pair)) malformed("text follows a closing quote")
        return Triple(key, value, rest.substring(pair.length))
    }

    /**
     * The value at the start of `text` and the text from the next key on. A
     * key is a word after pair delimiters that a key-value delimiter follows.
     */
    private fun splitAtNextKey(text: String): Pair<String, String> {
        var end = 0
        var word = -1
        var followsPair = false
        var i = 0
        while (i < text.length) {
            val c = text.codePointAt(i)
            if (c == pairDelimiter) {
                if (!followsPair) end = i
                word = -1
                followsPair = true
            } else {
                if (c == keyValueDelimiter) {
                    if (word >= 0) return text.substring(0, end) to text.substring(word)
                } else if (followsPair) {
                    word = i
                }
                followsPair = false
            }
            i += Character.charCount(c)
        }
        return (if (followsPair) text.substring(0, end) else text) to ""
    }

    private fun unquote(quoted: String): Pair<String, String> {
        val buffer = StringBuilder()
        var rest = quoted
        while (true) {
            val (text, special, after) = splitAtFirst(rest, QUOTE, BACKSLASH) ?: malformed("quoted value is not closed")
            buffer.append(text)
            if (special == QUOTE) return buffer.toString() to after
            val (c, next) = unescape(after) ?: malformed("invalid escape in quoted value")
            buffer.appendCodePoint(c)
            rest = next
        }
    }

    private fun unescape(text: String): Pair<Int, String>? {
        if (text.isEmpty()) return null
        val c = text.codePointAt(0)
        val rest = text.substring(Character.charCount(c))
        val decoded =
            when (c) {
                QUOTE, BACKSLASH, '/'.code -> c
                'b'.code -> 0x08
                'f'.code -> 0x0C
                'n'.code -> '\n'.code
                'r'.code -> '\r'.code
                't'.code -> '\t'.code
                'u'.code -> return unescapeUnicode(rest)
                else -> return null
            }
        return decoded to rest
    }

    private fun unescapeUnicode(text: String): Pair<Int, String>? {
        val (unit, rest) = utf16Unit(text) ?: return null
        if (unit !in 0xD800..0xDFFF) return unit to rest
        if (!rest.startsWith("\\u")) return null
        val (low, after) = utf16Unit(rest.substring(2)) ?: return null
        if (unit !in 0xD800..0xDBFF || low !in 0xDC00..0xDFFF) return null
        return Character.toCodePoint(unit.toChar(), low.toChar()) to after
    }

    private fun utf16Unit(text: String): Pair<Int, String>? {
        if (text.length < 4) return null
        val digits = text.substring(0, 4)
        if (!digits.all { it in '0'..'9' || it in 'a'..'f' || it in 'A'..'F' }) return null
        return digits.toInt(16) to text.substring(4)
    }
}
