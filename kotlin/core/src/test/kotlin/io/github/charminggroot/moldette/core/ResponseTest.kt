package io.github.charminggroot.moldette.core

import kotlin.test.Test
import kotlin.test.assertEquals

class ResponseTest {
    @Test
    fun statusCountsCountEachVariant() {
        val responses =
            listOf(
                Response.Ok(Mapped()),
                Response.Malformed(Malformed("unterminated quote")),
                Response.MissingRequired(listOf("order_id"), emptyList()),
                Response.Ok(Mapped()),
                Response.Emptied(listOf(EmptiedField("status", "type"))),
                Response.MissingRequired(listOf("amount"), listOf(EmptiedField("amount", "type"))),
                Response.Ok(Mapped()),
            )
        assertEquals(StatusCounts(ok = 3, malformed = 1, missingRequired = 2, emptied = 1), StatusCounts.of(responses))
    }

    @Test
    fun statusCountsAreZeroWithoutResponses() {
        assertEquals(StatusCounts(), StatusCounts.of(emptyList()))
    }

    @Test
    fun malformedShowsItsReason() {
        assertEquals("unterminated quote", Malformed("unterminated quote").toString())
    }
}
