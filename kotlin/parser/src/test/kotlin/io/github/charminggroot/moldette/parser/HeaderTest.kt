package io.github.charminggroot.moldette.parser

import io.github.charminggroot.moldette.core.Malformed
import io.github.charminggroot.moldette.core.SpecException
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFailsWith
import kotlin.test.assertFalse
import kotlin.test.assertIs
import kotlin.test.assertNotEquals
import kotlin.test.assertTrue

class HeaderTest {
    private fun named(vararg names: String): ParserSpec.Builder =
        ParserSpec.builder(Format.Delimited(','.code)).columns(names.toList()).header()

    @Test
    fun columnsAreReadByName() {
        val spec = named("id", "note", "total").field("total", "total").field("order", "id").build()
        val record = assertIs<ParseResult.Ok>(spec.parse("A-1,x,2")).record
        assertEquals("A-1", record.get("order"))
        assertEquals("2", record.get("total"))
        assertTrue(spec.hasHeader)
        assertFalse(ParserSpec.builder(Format.Json).build().hasHeader)
        for (path in listOf("0", "Total", "")) {
            assertFailsWith<SpecException.InvalidPath> { named("id", "total").field("f", path).build() }
        }
    }

    @Test
    fun aHeaderHasTheNamesOfTheColumnsAtTheirPositions() {
        val spec = named("id", "net, total").build()
        assertEquals(HeaderResult.Ok(emptyList()), spec.checkHeader("id,\"net, total\"\r\n"))
        assertEquals(HeaderResult.Ok(listOf("tax", "")), spec.checkHeader("id,\"net, total\",tax,"))
        for ((header, reason) in
            listOf(
                "\"net, total\",id" to "header column 0 is `net, total`, not `id`",
                "id" to "the header has no column 1, `net, total`",
                "" to "header column 0 is ``, not `id`",
                "id,\"x" to "quoted field is not closed",
            )
        ) {
            assertEquals(HeaderResult.Malformed(Malformed(reason)), spec.checkHeader(header))
        }
        assertEquals(HeaderResult.Ok(emptyList()), named().field("id", "0").build().checkHeader("a,b"))
    }

    @Test
    fun columnNamesAreUniqueAndForDelimitedRecordsOnly() {
        for (builder in listOf(
            named("a", "b", "a"),
            named("a", ""),
            ParserSpec.builder(Format.Json).columns(listOf("a")),
            ParserSpec.builder(Format.Json).header(),
        )) {
            assertFailsWith<SpecException.InvalidArgument> { builder.build() }
        }
        assertNotEquals(named("a").build(), ParserSpec.builder(Format.Delimited(','.code)).columns(listOf("a")).build())
    }
}
