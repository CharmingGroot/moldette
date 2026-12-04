package io.github.charminggroot.moldette.core

import kotlin.test.Test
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
}
