package io.github.charminggroot.moldette.core

import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertNull

class ExplainTest {
    private fun quantity(
        source: String,
        text: String,
    ): Explain {
        val read = ExplainRead(ExplainSource.Field(source), text)
        read.push(ExplainStep("trim", text.trim()))
        read.setValue(Value.Str(text.trim()))
        val field = ExplainField("quantity")
        field.push(ExplainRead(ExplainSource.Field("count"), null))
        field.push(read)
        val explain = Explain("order", 2)
        explain.push(field)
        return explain
    }

    @Test
    fun findsFieldsByName() {
        val explain = quantity("qty", " 3")
        assertEquals("order" to 2L, explain.schema to explain.version)
        val field = explain.field("quantity") ?: error("recorded field")
        assertNull(field.reads[0].text)
        val read = field.reads[1]
        assertEquals(ExplainSource.Field("qty"), read.source)
        assertEquals(" 3", read.text)
        assertEquals("trim", read.steps[0].op)
        assertEquals("3", read.steps[0].output)
        assertEquals(Value.Str("3"), read.value)
        assertNull(read.element)
        assertNull(explain.field("amount"))
    }

    @Test
    fun recordsTheElementOfAListItem() {
        val read = ExplainRead.withElement(ExplainSource.Field("ports"), "443", 1)
        assertEquals(1, read.element)
        assertEquals("443", read.text)
        assertNull(read.value)
    }

    @Test
    fun equalExplainsCompareEqual() {
        assertEquals(quantity("qty", " 3"), quantity("qty", " 3"))
    }
}
