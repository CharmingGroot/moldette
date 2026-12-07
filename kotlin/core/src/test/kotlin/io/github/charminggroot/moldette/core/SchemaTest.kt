package io.github.charminggroot.moldette.core

import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFailsWith
import kotlin.test.assertTrue

class SchemaTest {
    @Test
    fun buildsFieldsInDeclaredOrder() {
        val schema =
            OutputSchema
                .builder("order", 1)
                .field(Field("order_id", Type.STRING).required())
                .field(Field("amount", Type.FLOAT))
                .build()
        assertEquals(listOf("order_id", "amount"), schema.fields.map(Field::name))
        assertTrue(schema.field("order_id")?.isRequired == true)
    }

    @Test
    fun rejectsDuplicateAndEmptyNames() {
        val duplicate =
            assertFailsWith<SpecException.DuplicateField> {
                OutputSchema
                    .builder("order", 1)
                    .field(Field("id", Type.STRING))
                    .field(Field("id", Type.INT))
                    .build()
            }
        assertEquals("id", duplicate.name)
        assertFailsWith<SpecException.EmptyFieldName> {
            OutputSchema.builder("order", 1).field(Field("", Type.STRING)).build()
        }
    }

    @Test
    fun listFieldsTakeADefaultItemLimit() {
        val schema =
            OutputSchema
                .builder("host", 1)
                .field(Field("addresses", Type.IP).list())
                .field(Field("tags", Type.STRING).list().maxItems(8))
                .field(Field("name", Type.STRING))
                .build()
        assertEquals(listOf(Field.DEFAULT_MAX_ITEMS, 8, null), schema.fields.map(Field::itemLimit))
    }

    @Test
    fun rejectsItemMarksInNamesAndInvalidItemLimits() {
        fun build(field: Field) = OutputSchema.builder("host", 1).field(field).build()
        val invalid = assertFailsWith<SpecException.InvalidFieldName> { build(Field("tags[0]", Type.STRING)) }
        assertEquals("tags[0]", invalid.name)
        for (field in listOf(
            Field("tags", Type.STRING).list().maxItems(0),
            Field("tags", Type.STRING).list().maxItems(-1),
            Field("tags", Type.STRING).maxItems(8),
        )) {
            val err = assertFailsWith<SpecException.InvalidArgument> { build(field) }
            assertEquals("max_items", err.name)
        }
    }

    @Test
    fun versionsAreUnsigned32BitNumbers() {
        assertEquals(4_294_967_295, OutputSchema.builder("order", 4_294_967_295).build().version)
        assertFailsWith<IllegalArgumentException> { OutputSchema.builder("order", -1) }
        assertFailsWith<IllegalArgumentException> { OutputSchema.builder("order", 4_294_967_296) }
    }

    @Test
    fun fieldsCannotBeChangedAfterBuild() {
        val builder = OutputSchema.builder("order", 1).field(Field("id", Type.STRING)).field(Field("amount", Type.FLOAT))
        val schema = builder.build()
        builder.field(Field("placed_at", Type.TIMESTAMP))
        @Suppress("UNCHECKED_CAST")
        val fields = schema.fields as MutableList<Field>
        assertFailsWith<UnsupportedOperationException> { fields.add(Field("note", Type.STRING)) }
        assertEquals(listOf("id", "amount"), schema.fields.map(Field::name))
    }
}
