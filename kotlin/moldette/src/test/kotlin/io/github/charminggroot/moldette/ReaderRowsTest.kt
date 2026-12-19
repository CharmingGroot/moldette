package io.github.charminggroot.moldette

import io.github.charminggroot.moldette.config.Config
import io.github.charminggroot.moldette.config.Registry
import io.github.charminggroot.moldette.config.Specs
import io.github.charminggroot.moldette.core.FieldRecord
import io.github.charminggroot.moldette.core.Response
import io.github.charminggroot.moldette.spec.JsonResponse
import java.io.File
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFailsWith

/**
 * Maps rows that the caller's own CSV reader has already split, without the
 * parser layer, as `rust/examples/reader-rows` does: the configuration is built
 * once, and each input ties the source fields of the rules to its own columns
 * once. [Mapping] and [Binding] connect rows to the library; the functions
 * after them hold what the program decides about its files.
 */
class ReaderRowsTest {
    /** The mapper and resp of one configuration, checked and built once. */
    private class Mapping(
        yaml: String,
    ) {
        val specs: Specs
        val reads: List<String>

        init {
            val config = Config.fromYaml(yaml)
            check(!config.check().hasErrors()) { "the configuration has errors" }
            specs = config.build(Registry())
            checkNotNull(specs.mapper) { "the configuration needs a mapper section" }
            checkNotNull(specs.resp) { "the configuration needs a resp section" }
            reads =
                specs.lineage
                    ?.fields
                    .orEmpty()
                    .flatMap { field -> field.reads.map { it.field } }
                    .distinct()
        }

        /** Ties the mapping to one input: `column` gives the position of the column that holds a source field. */
        fun bind(column: (String) -> Int?): Binding {
            val columns = reads.mapNotNull { name -> column(name)?.let { name to it } }
            return Binding(this, columns, reads - columns.map { it.first }.toSet())
        }
    }

    /** A mapping and where its source fields are in one input. */
    private class Binding(
        private val mapping: Mapping,
        private val columns: List<Pair<String, Int>>,
        val missing: List<String>,
    ) {
        /** The response to one row; a cell `present` leaves out, or one the row is too short for, is a field without a value. */
        fun respond(
            row: List<String>,
            present: (String) -> Boolean,
        ): Response {
            val record = FieldRecord()
            for ((name, position) in columns) row.getOrNull(position)?.takeIf(present)?.let { record.insert(name, it) }
            return mapping.specs.resp!!.respond(mapping.specs.mapper!!.map(record))
        }
    }

    private fun normalize(name: String): String = name.trim().lowercase()

    private fun present(cell: String): Boolean = cell.isNotEmpty()

    private fun checkColumns(mapping: Mapping) {
        val listed = REQUIRED + OPTIONAL
        listed.firstOrNull { it !in mapping.reads }?.let { error("no rule reads `$it`") }
        mapping.reads.firstOrNull { it !in listed }?.let { error("`$it` is neither required nor optional") }
    }

    private fun bind(
        mapping: Mapping,
        header: List<String>,
    ): Binding {
        val names = header.map(::normalize)
        mapping.reads.firstOrNull { read -> names.count { it == normalize(read) } > 1 }?.let { error("the header has two columns `$it`") }
        val binding = mapping.bind { read -> names.indexOf(normalize(read)).takeIf { it >= 0 } }
        binding.missing.firstOrNull { it in REQUIRED }?.let { error("the header has no column `$it`") }
        return binding
    }

    /**
     * Stands for the CSV reader of the program. It reports nothing: a quote
     * that is not closed and a row of another width are for a real reader to
     * find.
     */
    private fun readRows(text: String): List<List<String>> {
        val rows = ArrayList<List<String>>()
        var row = ArrayList<String>()
        val cell = StringBuilder()
        var quoted = false
        var index = 0
        while (index < text.length) {
            val c = text[index]
            when {
                c == '"' && quoted && text.getOrNull(index + 1) == '"' -> {
                    cell.append('"')
                    index++
                }
                c == '"' && (quoted || cell.isEmpty()) -> quoted = !quoted
                c == ',' && !quoted -> {
                    row.add(cell.toString())
                    cell.setLength(0)
                }
                c == '\n' && !quoted -> {
                    row.add(cell.toString())
                    cell.setLength(0)
                    rows.add(row)
                    row = ArrayList()
                }
                c == '\r' && !quoted -> {}
                else -> cell.append(c)
            }
            index++
        }
        if (cell.isNotEmpty() || row.isNotEmpty()) {
            row.add(cell.toString())
            rows.add(row)
        }
        return rows
    }

    private fun process(
        mapping: Mapping,
        text: String,
        present: (String) -> Boolean = ::present,
    ): List<String> {
        val rows = readRows(text)
        val binding = bind(mapping, rows.firstOrNull() ?: return emptyList())
        return rows.drop(1).mapIndexed { index, row -> JsonResponse(binding.respond(row, present)).record(index + 2L).toJson() }
    }

    private fun mapping(): Mapping = Mapping(ORDERS).also(::checkColumns)

    @Test
    fun respondsAsTheExpectedOutputShows() {
        val mapping = mapping()
        assertEquals(EXPECTED.lines().dropLastWhile { it.isEmpty() }, process(mapping, STORE) + process(mapping, WEB))
    }

    @Test
    fun aRequiredColumnMustBeInTheHeader() {
        val failure = assertFailsWith<IllegalStateException> { process(mapping(), STORE.replace("Order ID", "Order No")) }
        assertEquals("the header has no column `order id`", failure.message)
    }

    @Test
    fun anOptionalColumnMayBeMissing() {
        val mapping = mapping()
        assertEquals(listOf("phone", "status"), bind(mapping, readRows(WEB).first()).missing)
    }

    @Test
    fun aSourceFieldWithTwoColumnsFails() {
        val twice = assertFailsWith<IllegalStateException> { process(mapping(), STORE.replace("Note", "phone")) }
        assertEquals("the header has two columns `phone`", twice.message)
        assertEquals(process(mapping(), STORE), process(mapping(), STORE.replace("Note", "Note,Note,")))
    }

    @Test
    fun aRuleMayNameItsSourceInAnotherCase() {
        val renamed = Mapping(ORDERS.replace("from: quantity", "from: Quantity"))
        assertEquals(process(mapping(), STORE), process(renamed, STORE))
    }

    @Test
    fun aRowWithFewerCellsFillsTheColumnsFromTheLeft() {
        assertEquals(
            listOf("""{"status":"missing_required","fields":["customer"],"emptied":[],"record":2}"""),
            process(mapping(), "Order ID,Phone,Status\nA-1\n"),
        )
        val header = "Order ID,Customer ID,Phone,Status\n"
        assertEquals(
            listOf("""{"status":"ok","fields":{"id":"A-1","customer":"C-1","status":"sent","reference":"A-1/C-1"},"emptied":[]}"""),
            process(mapping(), header + "A-1,C-1,,Shipped\n"),
        )
        assertEquals(
            listOf("""{"status":"ok","fields":{"id":"A-1","customer":"C-1","contact":"Shipped","status":"open","reference":"A-1/C-1"},"emptied":[]}"""),
            process(mapping(), header + "A-1,C-1,Shipped\n"),
        )
    }

    @Test
    fun aMisspelledSourceFieldIsFoundBeforeAnyInput() {
        val failure = assertFailsWith<IllegalStateException> { checkColumns(Mapping(ORDERS.replace("from: quantity", "from: quantty"))) }
        assertEquals("no rule reads `quantity`", failure.message)
    }

    @Test
    fun aKeptEmptyCellIsAValueForCoalesceAndFallback() {
        val row = "Order ID,Customer ID,Customer Email,Phone,Mobile\nA-2,,bo@example.com,,555-0142\n"
        assertEquals(
            listOf("""{"status":"ok","fields":{"id":"A-2","customer":"bo@example.com","contact":"555-0142","status":"open"},"emptied":[]}"""),
            process(mapping(), row),
        )
        assertEquals(
            listOf("""{"status":"ok","fields":{"id":"A-2","customer":"","contact":"","status":"open","reference":"A-2/"},"emptied":[]}"""),
            process(mapping(), row) { true },
        )
    }

    private companion object {
        val REQUIRED = listOf("order id")
        val OPTIONAL = listOf("customer id", "customer email", "phone", "mobile", "status", "quantity", "placed at")

        fun example(name: String): String = File("../../examples/reader-rows/$name").readText()

        val ORDERS = example("orders.yaml")
        val STORE = example("store.csv")
        val WEB = example("web.csv")
        val EXPECTED = example("expected.ndjson")
    }
}
