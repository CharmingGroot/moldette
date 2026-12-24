package io.github.charminggroot.moldette.core

import java.util.Collections

/**
 * A field, or an item of a list field as `name[index]`, that a mapper left
 * without a value, and what gave no value for its text (#157): in [by], the
 * name of the op without a value, `type` when the text did not convert to the
 * field type, or `max_items` when a list had more items than its field allows.
 */
public data class EmptiedField(
    public val name: String,
    public val by: String,
)

/**
 * Values produced by a mapper, keyed by output field name, with the fields
 * that ended up absent because an op or a conversion could not handle the
 * input (#5).
 */
@ConsistentCopyVisibility
public data class Mapped private constructor(
    private val entries: MutableList<Pair<String, Value>>,
    private val emptiedFields: MutableList<EmptiedField>,
) {
    public constructor() : this(ArrayList(), ArrayList())

    public fun insert(name: String, value: Value) {
        entries.add(name to value)
    }

    /** Reports the field `name` as emptied by `by`, as [EmptiedField.by] describes it. */
    public fun markEmptied(
        name: String,
        by: String,
    ) {
        emptiedFields.add(EmptiedField(name, by))
    }

    public fun get(name: String): Value? = entries.firstOrNull { it.first == name }?.second

    /** The values in insertion order. */
    public val values: List<Pair<String, Value>>
        get() = Collections.unmodifiableList(entries)

    public val emptied: List<EmptiedField>
        get() = Collections.unmodifiableList(emptiedFields)
}
