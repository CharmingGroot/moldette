package io.github.charminggroot.moldette.resp

import io.github.charminggroot.moldette.core.EmptiedField
import io.github.charminggroot.moldette.core.Field
import io.github.charminggroot.moldette.core.Mapped
import io.github.charminggroot.moldette.core.OutputSchema
import io.github.charminggroot.moldette.core.Response
import io.github.charminggroot.moldette.core.StatusCounts
import io.github.charminggroot.moldette.core.Type
import io.github.charminggroot.moldette.core.Value
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertIs

class ContractTest {
    private fun order(): OutputSchema =
        OutputSchema
            .builder("order", 1)
            .field(Field("id", Type.STRING).required())
            .field(Field("coupon", Type.STRING).required().deprecated())
            .field(Field("amount", Type.FLOAT).required())
            .field(Field("note", Type.STRING))
            .build()

    private fun complete(): Mapped =
        Mapped().apply {
            insert("id", Value.Str("A-1"))
            insert("amount", Value.Float(12.5))
        }

    private fun withEmptied(
        mapped: Mapped,
        vararg names: String,
    ): Mapped = mapped.apply { names.forEach { markEmptied(it, "type") } }

    @Test
    fun okReturnsMappedUnchanged() {
        val spec = RespSpec.builder(order()).build()
        val mapped = withEmptied(complete(), "note")
        assertEquals(Response.Ok(mapped), spec.respond(mapped))

        val emptyId =
            Mapped().apply {
                insert("amount", Value.Float(12.5))
                insert("id", Value.Str(""))
                insert("coupon", Value.Str("WELCOME"))
                insert("channel", Value.Str("web"))
            }
        assertEquals(Response.Ok(emptyId), spec.respond(emptyId))
    }

    @Test
    fun missingRequiredListsAbsentRequiredFieldsInSchemaOrder() {
        val spec = RespSpec.builder(order()).build()
        assertEquals(Response.MissingRequired(listOf("id", "amount"), emptyList()), spec.respond(Mapped()))
        val withoutAmount = Mapped().apply { insert("id", Value.Str("A-1")) }
        assertEquals(Response.MissingRequired(listOf("amount"), emptyList()), spec.respond(withoutAmount))
        val emptiedAmount =
            Mapped().apply {
                markEmptied("amount", "extract")
                insert("coupon", Value.Str("WELCOME"))
            }
        assertEquals(Response.MissingRequired(listOf("id", "amount"), listOf(EmptiedField("amount", "extract"))), spec.respond(emptiedAmount))
    }

    @Test
    fun deprecatedRequiredFieldsAreNotRequired() {
        val spec = RespSpec.builder(order()).strict().build()
        assertIs<Response.Ok>(spec.respond(complete()))
    }

    @Test
    fun strictFailsRecordsWithEmptiedFields() {
        val lenient = RespSpec.builder(order()).build()
        val strict = RespSpec.builder(order()).strict().build()
        val extra = complete().apply { insert("channel", Value.Str("web")) }
        assertEquals(Response.Ok(extra), strict.respond(extra))
        assertIs<Response.Ok>(lenient.respond(withEmptied(complete(), "discount", "note")))
        assertEquals(
            Response.Emptied(listOf(EmptiedField("note", "type"), EmptiedField("discount", "type"))),
            strict.respond(withEmptied(complete(), "discount", "note")),
        )
        assertEquals(
            Response.MissingRequired(listOf("id", "amount"), listOf(EmptiedField("note", "type"))),
            strict.respond(withEmptied(Mapped(), "note")),
        )
    }

    @Test
    fun batchRespondsInInputOrderAndCountsEachStatus() {
        val spec = RespSpec.builder(order()).strict().build()
        val records = listOf(complete(), Mapped(), withEmptied(complete(), "note"), complete())
        val expected = records.map(spec::respond)
        val (responses, counts) = spec.respondBatch(records)
        assertEquals(expected, responses)
        assertEquals(StatusCounts(ok = 2, malformed = 0, missingRequired = 1, emptied = 1), counts)
    }
}
