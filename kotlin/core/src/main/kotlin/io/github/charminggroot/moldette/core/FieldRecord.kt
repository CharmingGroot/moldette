package io.github.charminggroot.moldette.core

import java.util.Collections

/**
 * Fields extracted by a parser, as text.
 *
 * Absent fields are not stored. When a name is inserted more than once,
 * [get] returns the first value. A field read from every element of an array
 * holds a list of texts instead (#150).
 */
@ConsistentCopyVisibility
public data class FieldRecord private constructor(
    private val texts: MutableList<Pair<String, String>>,
    private val lists: MutableList<Pair<String, List<String>>>,
) {
    public constructor() : this(ArrayList(), ArrayList())

    public fun insert(name: String, value: String) {
        texts.add(name to value)
    }

    /**
     * Stores the texts of a field read from every element of an array; an
     * empty array gives an empty list, which is present.
     */
    public fun insertList(name: String, items: List<String>) {
        lists.add(name to items.toList())
    }

    public fun get(name: String): String? = texts.firstOrNull { it.first == name }?.second

    /** The texts of a field stored with [insertList]. */
    public fun getList(name: String): List<String>? = lists.firstOrNull { it.first == name }?.second

    /** The texts stored with [insert], in insertion order. */
    public val fields: List<Pair<String, String>>
        get() = Collections.unmodifiableList(texts)

    /** The number of texts and lists stored. */
    public val size: Int
        get() = texts.size + lists.size

    public fun isEmpty(): Boolean = texts.isEmpty() && lists.isEmpty()
}
