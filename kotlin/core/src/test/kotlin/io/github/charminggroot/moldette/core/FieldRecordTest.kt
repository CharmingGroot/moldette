package io.github.charminggroot.moldette.core

import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertNull

class FieldRecordTest {
    @Test
    fun emptyStringIsAValueAndMissingIsAbsent() {
        val record = FieldRecord()
        record.insert("memo", "")
        assertEquals("", record.get("memo"))
        assertNull(record.get("status"))
    }

    @Test
    fun listsAreKeptApartFromTexts() {
        val record = FieldRecord()
        record.insert("host", "web-1")
        record.insertList("ports", listOf("80", "443"))
        record.insertList("tags", emptyList())
        assertNull(record.get("ports"))
        assertEquals(2, record.getList("ports")?.size)
        assertEquals(emptyList(), record.getList("tags"))
        assertNull(record.getList("host"))
        assertEquals(3, record.size)
        assertEquals(listOf("host" to "web-1"), record.fields)
    }

    @Test
    fun firstValueWinsForRepeatedNames() {
        val record = FieldRecord()
        record.insert("a", "1")
        record.insert("a", "2")
        assertEquals("1", record.get("a"))
        assertEquals(2, record.size)
    }

    @Test
    fun storedListsDoNotChangeWithTheCallersList() {
        val items = mutableListOf("80")
        val record = FieldRecord()
        record.insertList("ports", items)
        items.add("443")
        assertEquals(listOf("80"), record.getList("ports"))
    }
}
