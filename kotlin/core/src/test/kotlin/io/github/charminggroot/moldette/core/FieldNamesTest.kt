package io.github.charminggroot.moldette.core

import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFailsWith

class FieldNamesTest {
    @Test
    fun rejectsEmptyAndRepeatedNames() {
        validateFieldNames(listOf("a", "b"))
        assertFailsWith<SpecException.EmptyFieldName> { validateFieldNames(listOf("a", "")) }
        val duplicate = assertFailsWith<SpecException.DuplicateField> { validateFieldNames(listOf("a", "b", "a")) }
        assertEquals("a", duplicate.name)
    }
}
