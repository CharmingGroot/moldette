package io.github.charminggroot.moldette.core

import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertNull
import kotlin.test.assertTrue

class MappedTest {
    @Test
    fun emptiedFieldsAreReportedAndAbsent() {
        val mapped = Mapped()
        mapped.insert("amount", Value.Float(12.5))
        mapped.markEmptied("ordered_at", "timestamp")
        assertEquals(Value.Float(12.5), mapped.get("amount"))
        assertNull(mapped.get("ordered_at"))
        assertEquals(listOf(EmptiedField("ordered_at", "timestamp")), mapped.emptied)
    }

    @Test
    fun startsEmpty() {
        val mapped = Mapped()
        assertTrue(mapped.values.isEmpty())
        assertEquals(Mapped(), mapped)
    }
}
