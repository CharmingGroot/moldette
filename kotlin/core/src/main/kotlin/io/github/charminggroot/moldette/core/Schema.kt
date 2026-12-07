package io.github.charminggroot.moldette.core

import java.util.Collections

/** Types an output field can have. */
public enum class Type {
    STRING,
    INT,
    FLOAT,
    BOOL,
    TIMESTAMP,
    IP,
}

@ConsistentCopyVisibility
public data class Field private constructor(
    public val name: String,
    public val type: Type,
    public val isRequired: Boolean,
    public val isDeprecated: Boolean,
    public val isList: Boolean,
    private val maxItems: Int?,
) {
    public constructor(name: String, type: Type) : this(name, type, false, false, false, null)

    /** Makes the field a list of values of its type. A list never holds lists. */
    public fun list(): Field = copy(isList = true)

    /**
     * The number of items a list field holds at most. The schema build fails
     * for zero or less, or a field that is not a list.
     */
    public fun maxItems(maxItems: Int): Field = copy(maxItems = maxItems)

    public fun required(): Field = copy(isRequired = true)

    public fun deprecated(): Field = copy(isDeprecated = true)

    /** The number of items a list field holds at most, or `null` for a field that is not a list. */
    public val itemLimit: Int?
        get() = if (isList) maxItems ?: DEFAULT_MAX_ITEMS else null

    internal fun checkItemLimit() {
        if (maxItems != null && (maxItems <= 0 || !isList)) {
            throw SpecException.InvalidArgument("max_items", maxItems.toString())
        }
    }

    public companion object {
        /** The number of items a list field holds at most, unless set with [maxItems] (#150). */
        public const val DEFAULT_MAX_ITEMS: Int = 1024
    }
}

/** A named, versioned set of output fields. Immutable once built. */
@ConsistentCopyVisibility
public data class OutputSchema private constructor(
    public val name: String,
    public val version: Long,
    public val fields: List<Field>,
) {
    public fun field(name: String): Field? = fields.find { it.name == name }

    public class Builder internal constructor(
        private val name: String,
        private val version: Long,
    ) {
        private val fields = ArrayList<Field>()

        public fun field(field: Field): Builder = apply { fields.add(field) }

        /**
         * Fails on an empty or repeated name, a name with `[` or `]`, which
         * mark list items in reports (#150), and an invalid `max_items`.
         *
         * @throws SpecException
         */
        public fun build(): OutputSchema {
            validateFieldNames(fields.map(Field::name))
            for (field in fields) {
                if ('[' in field.name || ']' in field.name) {
                    throw SpecException.InvalidFieldName(field.name)
                }
                field.checkItemLimit()
            }
            return OutputSchema(name, version, Collections.unmodifiableList(fields.toList()))
        }
    }

    public companion object {
        /** @throws IllegalArgumentException when `version` is not an unsigned 32-bit number. */
        @JvmStatic
        public fun builder(name: String, version: Long): Builder {
            requireVersion(version)
            return Builder(name, version)
        }
    }
}
