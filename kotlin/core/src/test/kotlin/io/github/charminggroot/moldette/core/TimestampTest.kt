package io.github.charminggroot.moldette.core

import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertNotNull
import kotlin.test.assertNull

class TimestampTest {
    @Test
    fun rejectsOutOfRangeParts() {
        assertNull(Timestamp.of(0, 1_000_000_000, 0))
        assertNull(Timestamp.of(0, -1, 0))
        assertNull(Timestamp.of(0, 0, 24 * 60 * 60))
        assertNotNull(Timestamp.of(0, 999_999_999, -(24 * 60 * 60 - 1)))
    }

    @Test
    fun readsRfc3339WithItsOffset() {
        assertEquals(Timestamp.of(1_704_067_200, 500_000_000, 9 * 60 * 60), Timestamp.parseRfc3339("2024-01-01T09:00:00.5+09:00"))
        assertEquals(Timestamp.of(1_704_067_200, 0, 0), Timestamp.parseRfc3339("2024-01-01T00:00:00Z"))
        for (text in listOf("2024-01-01", "2024-01-01T00:00:00", "1704067200", "")) {
            assertNull(Timestamp.parseRfc3339(text), text)
        }
    }
}
