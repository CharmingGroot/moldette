package io.github.charminggroot.moldette.core

import java.util.Collections

/**
 * Values produced by a mapper, keyed by output field name, with the fields
 * that ended up absent because an op or a conversion could not handle the
 * input (#5).
 */
@ConsistentCopyVisibility
public data class Mapped private constructor(
    private val entries: MutableList<Pair<String, Value>>,
    private val emptiedNames: MutableList<String>,
) {
    public constructor() : this(ArrayList(), ArrayList())

    public fun insert(name: String, value: Value) {
        entries.add(name to value)
    }

    public fun markEmptied(name: String) {
        emptiedNames.add(name)
    }

    public fun get(name: String): Value? = entries.firstOrNull { it.first == name }?.second

    /** The values in insertion order. */
    public val values: List<Pair<String, Value>>
        get() = Collections.unmodifiableList(entries)

    public val emptied: List<String>
        get() = Collections.unmodifiableList(emptiedNames)
}
