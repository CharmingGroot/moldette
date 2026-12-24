package io.github.charminggroot.moldette.config

import io.github.charminggroot.moldette.mapper.isNumber
import java.math.BigInteger

private val U64_MAX = BigInteger.ONE.shiftLeft(64).subtract(BigInteger.ONE)

internal class Cursor(
    val node: Node,
    val path: String,
) {
    fun error(kind: LoadErrorKind): LoadException = LoadException(kind, path, node.position)

    private fun mismatch(expected: ValueKind): LoadException = error(LoadErrorKind.TypeMismatch(expected))

    fun map(): MapReader {
        val value = node.value as? NodeValue.Map ?: throw mismatch(ValueKind.MAP)
        return MapReader(value.entries, this)
    }

    fun sequence(): List<Cursor> {
        val value = node.value as? NodeValue.Sequence ?: throw mismatch(ValueKind.SEQUENCE)
        return value.items.mapIndexed { i, item -> Cursor(item, indexPath(path, i)) }
    }

    fun <T> list(decode: (Cursor) -> T): List<T> = sequence().map(decode)

    fun string(): String =
        when (val value = node.value) {
            is NodeValue.Plain -> value.text
            is NodeValue.Text -> value.text
            else -> throw mismatch(ValueKind.STRING)
        }

    fun bool(): Boolean =
        when (val value = node.value) {
            is NodeValue.Bool -> value.value
            is NodeValue.Plain ->
                when (value.text) {
                    "true", "True", "TRUE" -> true
                    "false", "False", "FALSE" -> false
                    else -> throw mismatch(ValueKind.BOOL)
                }
            else -> throw mismatch(ValueKind.BOOL)
        }

    fun integer(
        max: Long,
        min: Long = 0,
    ): Long {
        val text =
            when (val value = node.value) {
                is NodeValue.Plain -> value.text
                is NodeValue.Number -> value.text
                else -> null
            }
        if (text.isNullOrEmpty() || !text.all { it in '0'..'9' }) throw mismatch(ValueKind.INTEGER)
        val number = BigInteger(text)
        if (number > U64_MAX || number > BigInteger.valueOf(max) || number < BigInteger.valueOf(min)) {
            throw error(LoadErrorKind.IntegerOutOfRange(text))
        }
        return number.toLong()
    }

    /** The text of a finite number, as written. */
    fun number(): String {
        val text =
            when (val value = node.value) {
                is NodeValue.Plain -> value.text
                is NodeValue.Number -> value.text
                else -> null
            }
        if (text == null || !isNumber(text)) throw mismatch(ValueKind.NUMBER)
        return text
    }

    fun character(): Int {
        val text = string()
        if (text.isEmpty() || text.codePointCount(0, text.length) != 1) throw mismatch(ValueKind.CHARACTER)
        return text.codePointAt(0)
    }
}

internal class MapReader(
    val entries: List<Entry>,
    val cursor: Cursor,
) {
    fun entries(): List<Pair<String, Cursor>> = entries.map { (key, node) -> key.text to Cursor(node, keyPath(cursor.path, key.text)) }

    fun allow(keys: List<String>) {
        val unknown = entries.find { it.key.text !in keys } ?: return
        throw keyError(LoadErrorKind.UnknownKey(unknown.key.text), unknown.key)
    }

    fun get(key: String): Cursor? = entries.find { it.key.text == key }?.let { Cursor(it.node, keyPath(cursor.path, key)) }

    fun require(key: String): Cursor = get(key) ?: throw cursor.error(LoadErrorKind.MissingKey(key))

    fun flag(key: String): Boolean = get(key)?.bool() ?: false

    fun oneOf(keys: List<String>): Pair<String, Cursor> = atMostOneOf(keys) ?: throw cursor.error(LoadErrorKind.MissingOneOf(keys))

    fun atMostOneOf(keys: List<String>): Pair<String, Cursor>? {
        val present = entries.filter { it.key.text in keys }
        val first = present.firstOrNull() ?: return null
        if (present.size > 1) {
            val second = present[1].key
            throw keyError(LoadErrorKind.ConflictingKeys(first.key.text, second.text), second)
        }
        return first.key.text to require(first.key.text)
    }

    fun conflict(): LoadException =
        if (entries.size >= 2) {
            keyError(LoadErrorKind.ConflictingKeys(entries[0].key.text, entries[1].key.text), entries[1].key)
        } else {
            cursor.error(LoadErrorKind.TypeMismatch(ValueKind.OP))
        }

    private fun keyError(
        kind: LoadErrorKind,
        key: Key,
    ): LoadException = LoadException(kind, cursor.path, key.position)
}
