package io.github.charminggroot.moldette.mapper

import io.github.charminggroot.moldette.core.EmptiedField
import io.github.charminggroot.moldette.core.Field
import io.github.charminggroot.moldette.core.FieldRecord
import io.github.charminggroot.moldette.core.OutputSchema
import io.github.charminggroot.moldette.core.SpecException
import io.github.charminggroot.moldette.core.Timestamp
import io.github.charminggroot.moldette.core.Type
import io.github.charminggroot.moldette.core.Value
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFailsWith
import kotlin.test.assertNull
import kotlin.test.assertTrue

class ContractTest {
    private fun schema(vararg fields: Field): OutputSchema =
        fields.fold(OutputSchema.builder("order", 1)) { builder, field -> builder.field(field) }.build()

    private fun record(vararg fields: Pair<String, String>): FieldRecord =
        FieldRecord().apply { for ((name, value) in fields) insert(name, value) }

    @Test
    fun mappedFollowsSchemaOrderAndHoldsOnlySchemaFields() {
        val spec = MapperSpec.builder(schema(Field("id", Type.STRING), Field("amount", Type.FLOAT), Field("status", Type.INT))).build()
        val mapped = spec.map(record("status" to "200", "note" to "gift", "amount" to "12.5", "id" to "A-1"))
        assertEquals(listOf("id" to Value.Str("A-1"), "amount" to Value.Float(12.5), "status" to Value.Int(200)), mapped.values)
        assertTrue(mapped.emptied.isEmpty())
    }

    @Test
    fun convertsTextToTheSchemaTypeOfEachField() {
        val spec =
            MapperSpec
                .builder(
                    schema(
                        Field("id", Type.STRING),
                        Field("quantity", Type.INT),
                        Field("amount", Type.FLOAT),
                        Field("paid", Type.BOOL),
                        Field("placed_at", Type.TIMESTAMP),
                        Field("client", Type.IP),
                    ),
                ).build()
        val mapped =
            spec.map(
                record(
                    "id" to "A-1",
                    "quantity" to "-3",
                    "amount" to "12.5",
                    "paid" to "true",
                    "placed_at" to "2023-11-15T07:13:20+09:00",
                    "client" to "192.0.2.1",
                ),
            )
        assertEquals(Value.Str("A-1"), mapped.get("id"))
        assertEquals(Value.Int(-3), mapped.get("quantity"))
        assertEquals(Value.Float(12.5), mapped.get("amount"))
        assertEquals(Value.Bool(true), mapped.get("paid"))
        assertEquals(Value.Timestamp(Timestamp.of(1_700_000_000, 0, 9 * 60 * 60)!!), mapped.get("placed_at"))
        assertEquals(Value.Ip(IpAddress.parse("192.0.2.1")!!), mapped.get("client"))
    }

    @Test
    fun reportsValuesOpsOrConversionCannotHandleAsEmptied() {
        val spec =
            MapperSpec
                .builder(schema(Field("id", Type.STRING), Field("amount", Type.FLOAT), Field("region", Type.STRING)))
                .rule(Rule("region", "region").extract("^([A-Z]{2})-"))
                .build()
        val mapped = spec.map(record("id" to "A-1", "amount" to "twelve", "region" to "north"))
        assertNull(mapped.get("amount"))
        assertNull(mapped.get("region"))
        assertEquals(listOf(EmptiedField("amount", "type"), EmptiedField("region", "extract")), mapped.emptied)
        assertEquals(Value.Str("A-1"), mapped.get("id"))
    }

    @Test
    fun leavesMissingSourcesAbsentWithoutReportingThemAsEmptied() {
        val spec =
            MapperSpec
                .builder(schema(Field("id", Type.STRING), Field("amount", Type.FLOAT), Field("quantity", Type.INT)))
                .rule(Rule("quantity", "qty").fallback("count"))
                .build()
        val mapped = spec.map(record("id" to "A-1"))
        assertNull(mapped.get("amount"))
        assertNull(mapped.get("quantity"))
        assertTrue(mapped.emptied.isEmpty())
    }

    @Test
    fun explainMapsAsMapDoes() {
        val spec =
            MapperSpec
                .builder(schema(Field("id", Type.STRING), Field("amount", Type.FLOAT)))
                .rule(Rule.coalesce("id", listOf("order_id", "id")))
                .build()
        val record = record("id" to "A-1", "amount" to "twelve")
        val (mapped, explain) = spec.explain(record)
        assertEquals(spec.map(record), mapped)
        assertEquals("order" to 1L, explain.schema to explain.version)
    }

    @Test
    fun rejectsRulesOutsideTheSchemaAndRepeatedRulesAtBuild() {
        fun order() = schema(Field("id", Type.STRING))
        val unknown = assertFailsWith<SpecException.UnknownField> { MapperSpec.builder(order()).rule(Rule("discount", "discount")).build() }
        assertEquals("discount", unknown.name)
        val repeated =
            assertFailsWith<SpecException.DuplicateRule> {
                MapperSpec.builder(order()).rule(Rule("id", "id")).rule(Rule("id", "order_id")).build()
            }
        assertEquals("id", repeated.name)
    }
}
