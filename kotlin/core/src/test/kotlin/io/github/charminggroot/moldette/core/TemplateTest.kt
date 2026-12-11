package io.github.charminggroot.moldette.core

import kotlin.test.Test
import kotlin.test.assertEquals

/** The `template` tests of `moldette-core`. */
class TemplateTest {
    @Test
    fun splitsTextAndFieldReferences() {
        fun text(text: String) = TemplatePiece.Text(text)

        fun field(name: String) = TemplatePiece.Field(name)
        val cases =
            listOf(
                "{date}T{time}" to listOf(field("date"), text("T"), field("time")),
                "{{{a}}}" to listOf(text("{"), field("a"), text("}")),
                "{{a}}" to listOf(text("{a}")),
                "plain" to listOf(text("plain")),
                "" to listOf(),
                "{a.b-c}" to listOf(field("a.b-c")),
                "{a" to null,
                "{}" to null,
                "a}" to null,
                "{a}}" to null,
                "{a{b}" to null,
            )
        for ((template, expected) in cases) {
            assertEquals(expected?.filterIsInstance<TemplatePiece.Field>()?.map { it.name }, templateFields(template), template)
            assertEquals(expected, parseTemplate(template), template)
        }
    }
}
