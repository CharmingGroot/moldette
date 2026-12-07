package io.github.charminggroot.moldette.config

import io.github.charminggroot.moldette.core.SpecException

/**
 * The argument map of a caller-defined op or format, read by its [Registry]
 * constructor. Keys the constructor leaves unread are rejected.
 */
public class Arguments private constructor(
    internal val entries: List<Entry>,
    private val path: String,
    private val position: Position?,
    private val read: BooleanArray?,
) {
    internal constructor(entries: List<Entry>, path: String, position: Position?) :
        this(entries.readOnly(), path, position, null)

    public fun isEmpty(): Boolean = entries.isEmpty()

    public fun containsKey(key: String): Boolean = entries.any { it.key.text == key }

    /**
     * Reads `key` as a string. A missing key or a value of another kind
     * fails with its key path and position.
     *
     * @throws LoadException
     */
    public fun string(key: String): String = read(key).string()

    /** Reads `key` as a single code point. */
    public fun character(key: String): Int = read(key).character()

    /** Reads `key` as a non-negative integer that fits in an `Int`. */
    public fun integer(key: String): Int = read(key).integer(Int.MAX_VALUE.toLong()).toInt()

    /** Reads `key` as a non-negative integer that fits in a `Long`. */
    public fun long(key: String): Long = read(key).integer(Long.MAX_VALUE)

    public fun bool(key: String): Boolean = read(key).bool()

    /** Reads `key` as a sequence and returns its items in declared order. */
    public fun list(key: String): List<Argument> = Argument(read(key)).list()

    /**
     * Reads `key` as a map and returns its entries in declared order. Every
     * entry counts as read.
     */
    public fun map(key: String): List<Pair<String, Argument>> = Argument(read(key)).map()

    /**
     * Reports `error`, found by the constructor in the value of `key`, at
     * the key path and position of that value.
     */
    public fun specError(
        key: String,
        error: SpecException,
    ): LoadException = keyError(key, LoadErrorKind.Spec(error))

    internal fun keyError(
        key: String,
        kind: LoadErrorKind,
    ): LoadException {
        val position = entries.find { it.key.text == key }?.node?.position ?: position
        return LoadException(kind, keyPath(path, key), position)
    }

    internal fun error(kind: LoadErrorKind): LoadException = LoadException(kind, path, position)

    internal fun unread(): Arguments = Arguments(entries, path, position, BooleanArray(entries.size))

    internal fun rejectUnread() {
        val index = read?.indexOfFirst { !it } ?: return
        if (index < 0) return
        val key = entries[index].key
        throw LoadException(LoadErrorKind.UnknownKey(key.text), path, key.position)
    }

    private fun read(key: String): Cursor {
        val index = entries.indexOfFirst { it.key.text == key }
        if (index < 0) throw LoadException(LoadErrorKind.MissingKey(key), path, position)
        read?.set(index, true)
        return Cursor(entries[index].node, keyPath(path, key))
    }

    override fun equals(other: Any?): Boolean = other is Arguments && entries == other.entries && path == other.path

    override fun hashCode(): Int = 31 * entries.hashCode() + path.hashCode()

    override fun toString(): String = "Arguments(path=$path, keys=${entries.map { it.key.text }})"
}

/**
 * One item of a list argument or one value of a map argument, read with the
 * same checks as a key of [Arguments].
 */
public class Argument internal constructor(
    private val cursor: Cursor,
) {
    public fun string(): String = cursor.string()

    public fun character(): Int = cursor.character()

    public fun integer(): Int = cursor.integer(Int.MAX_VALUE.toLong()).toInt()

    public fun long(): Long = cursor.integer(Long.MAX_VALUE)

    public fun bool(): Boolean = cursor.bool()

    public fun list(): List<Argument> = cursor.sequence().map(::Argument)

    public fun map(): List<Pair<String, Argument>> = cursor.map().entries().map { (key, value) -> key to Argument(value) }

    /**
     * Reports `error`, found by the constructor in this value, at its key
     * path and position.
     */
    public fun specError(error: SpecException): LoadException = cursor.error(LoadErrorKind.Spec(error))
}
