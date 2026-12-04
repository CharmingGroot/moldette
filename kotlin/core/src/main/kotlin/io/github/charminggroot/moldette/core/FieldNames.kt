@file:JvmName("FieldNames")

package io.github.charminggroot.moldette.core

/**
 * Checks that every name is non-empty and appears once. Shared by every
 * builder that declares named fields.
 *
 * @throws SpecException.EmptyFieldName for an empty name.
 * @throws SpecException.DuplicateField for a repeated name.
 */
public fun validateFieldNames(names: Iterable<String>) {
    val seen = HashSet<String>()
    for (name in names) {
        if (name.isEmpty()) {
            throw SpecException.EmptyFieldName()
        }
        if (!seen.add(name)) {
            throw SpecException.DuplicateField(name)
        }
    }
}
