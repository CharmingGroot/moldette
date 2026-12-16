package io.github.charminggroot.moldette.resp

import io.github.charminggroot.moldette.core.Field
import io.github.charminggroot.moldette.core.Mapped
import io.github.charminggroot.moldette.core.OutputSchema
import io.github.charminggroot.moldette.core.Response
import io.github.charminggroot.moldette.core.StatusCounts
import io.github.charminggroot.moldette.core.Timestamp
import io.github.charminggroot.moldette.core.Type
import io.github.charminggroot.moldette.core.Value
import java.util.concurrent.Callable
import java.util.concurrent.Executors
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertTrue

class RespSpecTest {
    private fun orderBuilder(): RespSpec.Builder {
        val schema =
            OutputSchema
                .builder("order", 1)
                .field(Field("order_id", Type.STRING).required())
                .field(Field("amount", Type.FLOAT).required())
                .field(Field("coupon", Type.STRING).required().deprecated())
                .field(Field("status", Type.STRING))
                .field(Field("ordered_at", Type.TIMESTAMP).required())
                .build()
        return RespSpec.builder(schema)
    }

    private fun orderedAt(): Value = Value.Timestamp(Timestamp.of(1_700_000_000, 0, 0) ?: error("valid"))

    private fun completeOrder(): Mapped =
        Mapped().apply {
            insert("order_id", Value.Str("A-1"))
            insert("amount", Value.Float(12.5))
            insert("ordered_at", orderedAt())
        }

    @Test
    fun schemaExposesNameAndVersion() {
        val spec = orderBuilder().build()
        assertEquals("order" to 1L, spec.schema.name to spec.schema.version)
    }

    @Test
    fun strictListsEmptiedFieldsInSchemaOrderThenUnknownOnes() {
        val mapped = completeOrder()
        mapped.markEmptied("channel")
        mapped.markEmptied("status")
        mapped.markEmptied("channel")
        mapped.markEmptied("coupon")
        assertEquals(
            Response.Emptied(listOf("coupon", "status", "channel")),
            orderBuilder().strict().build().respond(mapped),
        )
    }

    @Test
    fun strictReportsMissingRequiredBeforeEmptiedFields() {
        val mapped = Mapped()
        mapped.insert("amount", Value.Float(12.5))
        mapped.markEmptied("status")
        mapped.markEmptied("ordered_at")
        assertEquals(
            Response.MissingRequired(listOf("order_id", "ordered_at"), listOf("status", "ordered_at")),
            orderBuilder().strict().build().respond(mapped),
        )
    }

    @Test
    fun batchOfNoRecordsIsEmpty() {
        val (responses, counts) = orderBuilder().build().respondBatch(emptyList())
        assertTrue(responses.isEmpty())
        assertEquals(StatusCounts(), counts)
    }

    @Test
    fun sharedSpecMatchesSingleThreadedResponses() {
        val records =
            (0..<64).map { i ->
                Mapped().apply {
                    insert("amount", Value.Float(i.toDouble()))
                    if (i % 2 == 0) insert("order_id", Value.Str("A-$i"))
                    if (i % 3 == 0) {
                        insert("ordered_at", orderedAt())
                    } else if (i % 5 == 0) {
                        markEmptied("ordered_at")
                    }
                    if (i % 7 == 0) markEmptied("status")
                }
            }
        val pool = Executors.newFixedThreadPool(4)
        try {
            for (spec in listOf(orderBuilder().build(), orderBuilder().strict().build())) {
                val responses = records.map(spec::respond)
                val expected = responses to StatusCounts.of(responses)
                val results = pool.invokeAll((0..<4).map { Callable { spec.respondBatch(records) } })
                for (result in results) {
                    assertEquals(expected, result.get())
                }
            }
        } finally {
            pool.shutdown()
        }
    }
}
