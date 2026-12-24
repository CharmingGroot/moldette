package io.github.charminggroot.moldette.parser

import io.github.charminggroot.moldette.core.PatternErrorKind
import io.github.charminggroot.moldette.core.SpecException
import java.util.concurrent.Callable
import java.util.concurrent.Executors
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFailsWith
import kotlin.test.assertIs
import kotlin.test.assertNotEquals

class ParserSpecTest {
    private val csv = Format.Delimited(',')
    private val logfmt = Format.Kv(' ', '=')

    @Test
    fun valueEndIsForKvOnly() {
        ParserSpec.builder(logfmt).valueEnd(ValueEnd.NEXT_KEY).build()
        ParserSpec.builder(Format.Json).valueEnd(ValueEnd.PAIR_DELIMITER).build()
        for (format in listOf(Format.Json, Format.Delimited(','.code))) {
            assertFailsWith<SpecException.InvalidArgument> { ParserSpec.builder(format).valueEnd(ValueEnd.NEXT_KEY).build() }
        }
    }

    private fun spec(
        format: Format,
        vararg fields: Pair<String, String>,
    ): ParserSpec = fields.fold(ParserSpec.builder(format)) { builder, (name, path) -> builder.field(name, path) }.build()

    private fun fields(result: ParseResult) = assertIs<ParseResult.Ok>(result).record.fields

    @Test
    fun customReadsRecordsWithoutTheirTrailingLineBreak() {
        val spec = spec(Format.custom(Columns), "order_id" to "0..4", "reference" to "0..4")
        for (raw in listOf("A-1 12.50\n", "A-1 12.50\r\n")) {
            assertEquals(listOf("order_id" to "A-1", "reference" to "A-1"), fields(spec.parse(raw)), raw)
        }
    }

    @Test
    fun customEmptyAsNoneLeavesBlankColumnsAbsent() {
        val strict = spec(Format.custom(Columns), "order_id" to "0..4", "status" to "4..8")
        assertEquals(listOf("order_id" to "A-1", "status" to ""), fields(strict.parse("A-1     x")))
        val lenient = ParserSpec.builder(Format.custom(Columns)).field("order_id", "0..4").field("status", "4..8").emptyAsNone().build()
        assertEquals(listOf("order_id" to "A-1"), fields(lenient.parse("A-1     x")))
    }

    @Test
    fun customFormatsAreEqualOnlyWhenTheyShareTheParserCall() {
        val format = Format.custom(Columns)
        assertEquals(format, format)
        assertNotEquals(Format.custom(Columns), format)
    }

    @Test
    fun specsBuiltByTheSameCallsAreEqual() {
        fun build() =
            ParserSpec
                .builder(Format.Regex("^(?P<time>\\S+) (?P<app>\\S+) (?P<body>.*)$"))
                .field("time", "time")
                .field("app", "app")
                .body("body", spec(Format.Json, "order_id" to "/order_id"))
                .emptyAsNone()
                .build()
        assertEquals(build(), build())
        assertEquals(spec(logfmt, "order_id" to "order_id"), spec(logfmt, "order_id" to "order_id"))
    }

    @Test
    fun specsDifferInAnyDeclaredInput() {
        val base = spec(csv, "order_id" to "0", "amount" to "1")
        val others =
            listOf(
                spec(Format.Delimited(';'), "order_id" to "0", "amount" to "1"),
                spec(csv, "amount" to "1", "order_id" to "0"),
                spec(csv, "order_id" to "0", "total" to "1"),
                spec(csv, "order_id" to "0", "amount" to "2"),
                spec(csv, "order_id" to "0"),
                ParserSpec.builder(csv).field("order_id", "0").field("amount", "1").emptyAsNone().build(),
                ParserSpec.builder(csv).field("order_id", "0").body("1", spec(Format.Json, "amount" to "/amount")).build(),
            )
        for (other in others) assertNotEquals(base, other)
    }

    @Test
    fun composeAppendsBodyFieldsAfterHeaderFields() {
        val spec =
            ParserSpec
                .builder(Format.Regex("^(?P<time>\\S+) (?P<app>\\S+) (?P<body>.*)$"))
                .field("time", "time")
                .field("app", "app")
                .field("message", "body")
                .body("body", spec(Format.Json, "order_id" to "/order_id", "amount" to "/amount"))
                .build()
        val line = """2026-11-18T10:00:00Z app {"order_id":"A-1","amount":12.5}"""
        for (raw in listOf(line, "$line\n")) {
            assertEquals(
                listOf(
                    "time" to "2026-11-18T10:00:00Z",
                    "app" to "app",
                    "message" to """{"order_id":"A-1","amount":12.5}""",
                    "order_id" to "A-1",
                    "amount" to "12.5",
                ),
                fields(spec.parse(raw)),
            )
        }
    }

    @Test
    fun composeRejectsNamesRepeatedAcrossHeaderAndBodies() {
        assertFailsWith<io.github.charminggroot.moldette.core.SpecException.DuplicateField> {
            ParserSpec.builder(csv).field("id", "0").body("1", spec(Format.Json, "id" to "/id")).build()
        }
    }

    @Test
    fun customParserExceptionReachesTheCallerAndLeavesTheSpecUsable() {
        val spec = spec(Format.custom(Columns), "id" to "0..4")
        val throwing =
            spec(
                Format.custom(
                    object : Parser<String> {
                        override val name: String get() = "throwing"

                        override fun path(path: String): String = path

                        override fun read(
                            raw: String,
                            paths: List<String>,
                            values: Array<String?>,
                        ): io.github.charminggroot.moldette.core.Malformed? {
                            check(raw.isNotEmpty()) { "empty record" }
                            values[0] = raw
                            return null
                        }
                    },
                ),
                "id" to "id",
            )
        assertFailsWith<IllegalStateException> { throwing.parse("") }
        assertEquals(listOf("id" to "x"), fields(throwing.parse("x")))
        assertEquals(listOf("id" to "A-1"), fields(spec.parse("A-1 x")))
    }

    @Test
    fun oneSpecGivesTheSameRecordsAcrossThreads() {
        val spec = spec(Format.Json, "id" to "/id", "skus" to "/items/-/sku", "doc" to "")
        val raws = (0..<64).map { """{"id":"A-$it","items":[{"sku":"S-$it"},{"sku":null}]}""" }
        val expected = raws.map { spec.parse(it) }
        val pool = Executors.newFixedThreadPool(4)
        try {
            for (result in pool.invokeAll((0..<4).map { Callable { raws.map { spec.parse(it) } } })) assertEquals(expected, result.get())
        } finally {
            pool.shutdown()
        }
    }

    @Test
    fun parseWithScratchParsesAsParse() {
        val regex =
            spec(
                Format.Regex("""^(?P<method>[A-Z]+) (?P<path>[^?\s]*)(?:\?(?P<query>\S*))?$"""),
                "path" to "path",
                "query" to "query",
            )
        val json = spec(Format.Json, "path" to "/path", "query" to "/query")
        for ((spec, raws) in listOf(
            regex to listOf("GET /orders?page=2", "GET /items", "not a request"),
            json to listOf("""{"path":"/orders","query":"page=2"}""", """{"path":"/items"}""", "{"),
        )) {
            val scratch = spec.scratch()
            for (raw in raws) assertEquals(spec.parse(raw), spec.parseWithScratch(raw, scratch), raw)
        }
    }

    @Test
    fun backtrackStepsAcceptAndBoundPatternsWithLookAround() {
        fun build(
            pattern: String,
            steps: Long,
        ) = ParserSpec.builder(Format.Regex(pattern)).field("verb", "verb").backtrackSteps(steps)

        val pattern = """^(?=.*HOST)(?<verb>\w+) (?<path>\S+)(?! secret)"""
        val rejected = assertFailsWith<SpecException.InvalidPattern> { build(pattern, 0).build() }
        assertEquals(PatternErrorKind.LOOK_AROUND, rejected.kind)
        assertFailsWith<SpecException.InvalidPath> { build("(?=a)(?<other>a)", 1000).build() }
        val large = assertFailsWith<SpecException.InvalidPattern> { build(pattern, 1000).regexSizeLimit(100).build() }
        assertEquals(PatternErrorKind.LIMIT, large.kind)
        val spec = build(pattern, 1000).build()
        assertEquals(spec, build(pattern, 1000).build())
        assertNotEquals(spec, build(pattern, 1001).build())
        for ((raw, expected) in listOf(
            "GET /a HOST=b\n" to null,
            "GET /a" to "record does not match the pattern",
            "GET ".repeat(1000) to "the pattern reached the limit of `backtrack_steps`",
        )) {
            val result = spec.parseWithScratch(raw, spec.scratch())
            assertEquals(spec.parse(raw), result)
            if (expected == null) {
                assertEquals("GET", assertIs<ParseResult.Ok>(result).record.get("verb"))
            } else {
                assertEquals(expected, assertIs<ParseResult.Malformed>(result).malformed.reason)
            }
        }
    }
}
