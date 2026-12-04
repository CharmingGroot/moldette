package io.github.charminggroot.moldette.parser

import io.github.charminggroot.moldette.core.Malformed
import io.github.charminggroot.moldette.core.SpecException
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFailsWith
import kotlin.test.assertIs
import kotlin.test.assertNull
import kotlin.test.assertTrue

/** Fixed-width columns written `start..end`. */
internal object Columns : Parser<IntRange> {
    override val name: String get() = "columns"

    override fun path(path: String): IntRange? {
        val parts = path.split("..")
        if (parts.size != 2) return null
        val start = parts[0].toIntOrNull() ?: return null
        val end = parts[1].toIntOrNull() ?: return null
        return start..<end
    }

    override fun read(
        raw: String,
        paths: List<IntRange>,
        values: Array<String?>,
    ): Malformed? {
        for ((i, path) in paths.withIndex()) {
            if (path.last >= raw.length) return Malformed("record is shorter than its columns")
            values[i] = raw.substring(path).trimEnd()
        }
        return null
    }
}

class ContractTest {
    private class Case(
        val format: Format,
        val paths: List<String>,
        val raw: String,
        val unreadable: String,
        val invalidPath: String,
    )

    private val cases =
        listOf(
            Case(Format.Json, listOf("/amount", "/id"), """{"id": "A-1", "amount": 12.50, "note": "gift"}""", """["A-1", 12.50]""", "id"),
            Case(Format.Delimited(','), listOf("1", "0"), "A-1,12.50,gift", "A-1,\"12.50,gift", "first"),
            Case(Format.Regex("^(?P<id>\\S+) (?P<amount>\\S+) (?P<note>\\S+)$"), listOf("amount", "id"), "A-1 12.50 gift", "A-1", "total"),
            Case(Format.Kv(' ', '='), listOf("amount", "id"), "id=A-1 amount=12.50 note=gift", "id=A-1 =12.50", "order id"),
            Case(Format.custom(Columns), listOf("4..10", "0..4"), "A-1 12.50 gift", "A-1", "0"),
        )

    private fun build(case: Case): ParserSpec = ParserSpec.builder(case.format).field("amount", case.paths[0]).field("id", case.paths[1]).build()

    @Test
    fun fieldRecordHoldsOnlyDeclaredFieldsInDeclaredOrder() {
        for (case in cases) {
            val record = assertIs<ParseResult.Ok>(build(case).parse(case.raw)).record
            assertEquals(listOf("amount" to "12.50", "id" to "A-1"), record.fields, case.format.toString())
            assertNull(record.get("note"))
        }
    }

    @Test
    fun unreadableRecordsAreMalformedWithAReason() {
        for (case in cases) {
            val spec = build(case)
            val malformed = assertIs<ParseResult.Malformed>(spec.parse(case.unreadable), case.format.toString())
            assertTrue(malformed.malformed.reason.isNotEmpty())
            assertIs<ParseResult.Ok>(spec.parse(case.raw))
        }
    }

    @Test
    fun rejectsInvalidPathsAndEmptyOrRepeatedNamesAtBuild() {
        for (case in cases) {
            val invalid = assertFailsWith<SpecException.InvalidPath> { ParserSpec.builder(case.format).field("id", case.invalidPath).build() }
            assertEquals(case.invalidPath, invalid.path)
            val repeated =
                assertFailsWith<SpecException.DuplicateField> {
                    ParserSpec.builder(case.format).field("id", case.paths[1]).field("id", case.paths[0]).build()
                }
            assertEquals("id", repeated.name)
            assertFailsWith<SpecException.EmptyFieldName> { ParserSpec.builder(case.format).field("", case.paths[1]).build() }
        }
    }
}
