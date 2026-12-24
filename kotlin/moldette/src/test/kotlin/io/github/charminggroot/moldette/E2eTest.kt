package io.github.charminggroot.moldette

import io.github.charminggroot.moldette.config.Config
import io.github.charminggroot.moldette.config.Lineage
import io.github.charminggroot.moldette.config.Registry
import io.github.charminggroot.moldette.config.Specs
import io.github.charminggroot.moldette.core.Context
import io.github.charminggroot.moldette.core.EmptiedField
import io.github.charminggroot.moldette.core.Field
import io.github.charminggroot.moldette.core.Malformed
import io.github.charminggroot.moldette.core.Mapped
import io.github.charminggroot.moldette.core.OutputSchema
import io.github.charminggroot.moldette.core.Response
import io.github.charminggroot.moldette.core.StatusCounts
import io.github.charminggroot.moldette.core.Timestamp
import io.github.charminggroot.moldette.core.Type
import io.github.charminggroot.moldette.core.Value
import io.github.charminggroot.moldette.mapper.MapperSpec
import io.github.charminggroot.moldette.mapper.Rule
import io.github.charminggroot.moldette.mapper.TimestampDefaults
import io.github.charminggroot.moldette.parser.Format
import io.github.charminggroot.moldette.parser.ParseResult
import io.github.charminggroot.moldette.parser.ParserSpec
import io.github.charminggroot.moldette.resp.RespSpec
import java.io.File
import java.net.InetAddress
import java.util.concurrent.Callable
import java.util.concurrent.Executors
import java.util.concurrent.atomic.AtomicReference
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFailsWith
import kotlin.test.assertIs
import kotlin.test.assertNotEquals
import kotlin.test.assertNotNull
import kotlin.test.assertTrue

private fun repositoryFile(path: String): String = File("../../$path").readText()

private val ACCESS_LOG_YAML = repositoryFile("rust/crates/moldette-config/tests/fixtures/nginx_access.yaml")
private val ACCESS_LOG_JSON = repositoryFile("rust/crates/moldette-config/tests/fixtures/nginx_access.json")
private val ACCESS_LOG = repositoryFile("rust/crates/moldette/tests/data/nginx_access.log")
private val ORDER_BODIES = repositoryFile("rust/crates/moldette-config/tests/fixtures/order_bodies.yaml")
private val ORDER_API_YAML = repositoryFile("rust/crates/moldette-config/tests/fixtures/order_api.yaml")
private val ORDER_API_NDJSON = repositoryFile("rust/crates/moldette/tests/data/order_api.ndjson")
private val ORDER_EXPORT_YAML = repositoryFile("rust/crates/moldette-config/tests/fixtures/order_export.yaml")
private val ORDER_EXPORT_CSV = repositoryFile("rust/crates/moldette/tests/data/order_export.csv")

private fun specs(yaml: String): Specs = Config.fromYaml(yaml).build(Registry())

private fun text(value: String): Value = Value.Str(value)

private fun ip(value: String): Value = Value.Ip(InetAddress.getByName(value))

private fun timestamp(
    seconds: Long,
    nanos: Int,
    offsetSeconds: Int,
): Value = Value.Timestamp(Timestamp.of(seconds, nanos, offsetSeconds)!!)

private fun ok(
    values: List<Pair<String, Value>>,
    emptied: List<EmptiedField> = emptyList(),
): Response {
    val mapped = Mapped()
    for ((name, value) in values) mapped.insert(name, value)
    for ((name, by) in emptied) mapped.markEmptied(name, by)
    return Response.Ok(mapped)
}

private fun missing(
    fields: List<String>,
    emptied: List<EmptiedField> = emptyList(),
): Response = Response.MissingRequired(fields, emptied)

private fun malformed(reason: String): Response = Response.Malformed(Malformed(reason))

private fun anyMalformed(): Response = malformed("")

private fun lines(text: String): List<String> = text.lines().dropLastWhile { it.isEmpty() }

private fun assertResponses(
    actual: List<Response>,
    expected: List<Response>,
) {
    assertEquals(expected.size, actual.size, "record count")
    actual.zip(expected).forEachIndexed { index, (actual, expected) ->
        if (actual is Response.Malformed && expected is Response.Malformed) {
            assertTrue(expected.malformed.reason in actual.malformed.reason, "record ${index + 1}: ${actual.malformed.reason}")
        } else {
            assertEquals(expected, actual, "record ${index + 1}")
        }
    }
}

private fun counts(counts: StatusCounts): List<Long> = listOf(counts.ok, counts.malformed, counts.missingRequired, counts.emptied)

class E2eTest {
    private fun accessLog(): Pipeline = Pipeline.fromSpecs(specs(ACCESS_LOG_YAML))

    @Test
    fun processesAccessLogFileFromYamlAndJson() {
        for (config in listOf(Config.fromYaml(ACCESS_LOG_YAML), Config.fromJson(ACCESS_LOG_JSON))) {
            val specs = config.build(Registry())
            val schema = specs.schemas[0]
            assertEquals("access" to 1L, schema.name to schema.version)
            assertEquals(schema, specs.mapper?.schema)
            assertEquals(schema, specs.resp?.schema)
            val pipeline = Pipeline.fromSpecs(specs)

            val (responses, statusCounts) = pipeline.processBatch(lines(ACCESS_LOG))

            assertResponses(
                responses,
                listOf(
                    malformed("record does not match the pattern"),
                    ok(
                        listOf(
                            "client" to ip("198.51.100.2"),
                            "time" to timestamp(1_794_996_932, 0, 0),
                            "method" to text("GET"),
                            "path" to text("/orders"),
                            "http_version" to text("1.1"),
                            "status" to Value.Int(200),
                            "status_class" to text("success"),
                            "bytes" to Value.Int(512),
                            "user_agent" to text("curl/8.5.0"),
                            "referer" to text("-"),
                            "site" to text("web-01"),
                        ),
                    ),
                    ok(
                        listOf(
                            "client" to ip("203.0.113.8"),
                            "time" to timestamp(1_794_996_940, 0, 0),
                            "method" to text("POST"),
                            "path" to text("/orders"),
                            "http_version" to text("2.0"),
                            "status" to Value.Int(404),
                            "status_class" to text("client_error"),
                            "bytes" to Value.Int(0),
                            "user_agent" to text("Mozilla/5.0"),
                            "referer" to text("https://shop.example/cart"),
                            "site" to text("web-01"),
                        ),
                    ),
                    ok(
                        listOf(
                            "client" to ip("203.0.113.9"),
                            "time" to timestamp(1_794_996_965, 0, 32_400),
                            "method" to text("GET"),
                            "path" to text("/search"),
                            "http_version" to text("1.0"),
                            "status" to Value.Int(304),
                            "status_class" to text("redirection"),
                            "user_agent" to text("Mozilla/5.0"),
                            "site" to text("web-01"),
                        ),
                        listOf(EmptiedField("bytes", "type")),
                    ),
                    ok(
                        listOf(
                            "client" to ip("2001:db8::1"),
                            "time" to timestamp(1_794_996_970, 0, 0),
                            "method" to text("DELETE"),
                            "path" to text("/orders/A-3"),
                            "http_version" to text("1.1"),
                            "status" to Value.Int(503),
                            "status_class" to text("server_error"),
                            "bytes" to Value.Int(0),
                            "user_agent" to text("curl/8.5.0"),
                            "referer" to text("-"),
                            "site" to text("web-01"),
                        ),
                    ),
                    missing(listOf("client"), listOf(EmptiedField("client", "type"))),
                    missing(listOf("time"), listOf(EmptiedField("time", "timestamp"))),
                    malformed("record does not match the pattern"),
                    ok(
                        listOf(
                            "client" to ip("203.0.113.13"),
                            "time" to timestamp(1_794_997_000, 0, 0),
                            "method" to text("GET"),
                            "path" to text("/health"),
                            "http_version" to text("3"),
                            "status" to Value.Int(200),
                            "status_class" to text("success"),
                            "bytes" to Value.Int(2),
                            "user_agent" to text("curl/8.5.0"),
                            "referer" to text("-"),
                            "site" to text("web-01"),
                        ),
                    ),
                ),
            )
            assertEquals(listOf(5L, 2L, 2L, 0L), counts(statusCounts))
        }
    }

    @Test
    fun batchRespondsAsProcessForEachRecord() {
        val pipeline = accessLog()
        val (responses, _) = pipeline.processBatch(lines(ACCESS_LOG))
        assertEquals(lines(ACCESS_LOG).map(pipeline::process), responses)

        val (malformed, statusCounts) = pipeline.processBatch(listOf("GET /orders 200"))
        assertIs<Response.Malformed>(malformed.single())
        assertEquals(listOf(0L, 1L, 0L, 0L), counts(statusCounts))
        assertEquals(emptyList<Response>() to StatusCounts(), pipeline.processBatch(emptyList()))
    }

    @Test
    fun iterRespondsAsProcessWithForEachRecordAndIteratesAgain() {
        val pipeline = accessLog()
        val context = Context()
        val expected = lines(ACCESS_LOG).map { pipeline.processWith(it, context) }
        assertIs<Response.Malformed>(expected[0])
        val responses = pipeline.processIter(lines(ACCESS_LOG), context)
        assertEquals(expected, responses.toList())
        assertEquals(expected, responses.toList())
        assertEquals(emptyList(), pipeline.processIter(emptyList(), context).toList())
    }

    @Test
    fun explainRespondsAsProcessAndSkipsMalformedRecords() {
        val pipeline = accessLog()
        for (line in lines(ACCESS_LOG)) {
            val (response, explain) = pipeline.explain(line)
            assertEquals(response is Response.Malformed, explain == null)
            assertEquals(pipeline.process(line), response)
        }

        val explain = assertNotNull(pipeline.explain(lines(ACCESS_LOG)[1]).second)
        assertEquals("access" to 1L, explain.schema to explain.version)
        assertEquals("198.51.100.2, 203.0.113.7", explain.field("client")?.reads?.get(0)?.text)
    }

    @Test
    fun needsParserMapperAndRespSections() {
        val withoutResp = ACCESS_LOG_YAML.substringBefore("\nresp:")
        val missing = assertFailsWith<MissingSectionException> { Pipeline.fromSpecs(specs(withoutResp)) }
        assertEquals(listOf("resp"), missing.sections)
        assertEquals("configuration has no resp section", missing.message)

        val parserOnly = "parser: {format: kv, pair_delimiter: ' ', key_value_delimiter: '=', fields: {id: id}}"
        val sections = assertFailsWith<MissingSectionException> { Pipeline.fromSpecs(specs(parserOnly)) }.sections
        assertEquals(listOf("mapper", "resp"), sections)
        @Suppress("UNCHECKED_CAST")
        assertFailsWith<UnsupportedOperationException> { (sections as MutableList<String>).clear() }
    }

    @Test
    fun sharesOnePipelineAcrossThreads() {
        val pipeline = accessLog()
        val raws = List(64) { lines(ACCESS_LOG) }.flatten()
        val expected = raws.map(pipeline::process)
        val shared = pipeline.processIter(raws, Context())
        val executor = Executors.newFixedThreadPool(8)
        try {
            val workers =
                (0 until 8).map {
                    executor.submit(Callable { listOf(pipeline.processBatch(raws).first, pipeline.processIter(raws, Context()).toList(), shared.toList()) })
                }
            for (worker in workers) assertEquals(List(3) { expected }, worker.get())
        } finally {
            executor.shutdown()
        }
    }

    private data class Responded(
        val digest: String,
        val responses: List<Response>,
        val lineage: Lineage?,
    )

    private fun respondAll(specs: Specs): Responded {
        val pipeline = Pipeline.fromSpecs(specs)
        return Responded(specs.digest, lines(ACCESS_LOG).map(pipeline::process), specs.lineage)
    }

    @Test
    fun sharesSpecsAcrossThreadsAndReplacesThemByReference() {
        val first = specs(ACCESS_LOG_YAML)
        val second = specs(ACCESS_LOG_YAML.replace("constant: web-01", "constant: web-02"))
        assertNotEquals(first.digest, second.digest)
        val expected = listOf(respondAll(first), respondAll(second))
        assertNotEquals(expected[0].responses, expected[1].responses)
        assertNotEquals(expected[0].lineage, expected[1].lineage)

        val current = AtomicReference(first)
        val executor = Executors.newFixedThreadPool(8)
        try {
            val workers = (0 until 8).map { executor.submit(Callable { respondAll(current.get()) }) }
            val held = current.get()
            current.set(second)
            assertEquals(expected[0], respondAll(held))
            for (worker in workers) assertTrue(worker.get() in expected)
        } finally {
            executor.shutdown()
        }
        assertEquals(expected[1], respondAll(current.get()))
    }

    private fun orderExport(yaml: String): Pipeline = Pipeline.fromSpecs(specs(yaml))

    private fun rows(): String {
        assertTrue(ORDER_EXPORT_CSV.startsWith(HEADER), "header row names the columns in order")
        return ORDER_EXPORT_CSV.removePrefix(HEADER)
    }

    @Test
    fun processesCsvRowsAfterTheHeaderRow() {
        val pipeline = orderExport(ORDER_EXPORT_YAML)
        val emptied =
            listOf(
                EmptiedField("placed_at", "timestamp"),
                EmptiedField("quantity", "type"),
                EmptiedField("unit_price", "type"),
                EmptiedField("gift", "lookup"),
            )
        assertEquals(missing(listOf("placed_at", "quantity"), emptied), pipeline.process(HEADER))

        val (responses, statusCounts) = pipeline.processBatch(lines(rows()))

        assertResponses(
            responses,
            listOf(
                ok(
                    listOf(
                        "id" to text("A-2001"),
                        "placed_at" to timestamp(1_794_994_200, 0, 0),
                        "customer" to text("C-100"),
                        "product" to text("Notebook"),
                        "quantity" to Value.Int(3),
                        "unit_price" to Value.Float(4.5),
                        "gift" to Value.Bool(false),
                    ),
                ),
                ok(
                    listOf(
                        "id" to text("A-2002"),
                        "placed_at" to timestamp(1_794_994_275, 0, 0),
                        "customer" to text("C-101"),
                        "product" to text("Desk lamp, brass"),
                        "quantity" to Value.Int(1),
                        "unit_price" to Value.Float(39.9),
                        "gift" to Value.Bool(true),
                        "note" to text("""Leave at the "side" door"""),
                    ),
                ),
                ok(
                    listOf(
                        "id" to text("A-2003"),
                        "placed_at" to timestamp(1_794_994_320, 0, 0),
                        "product" to text("Pencil"),
                        "quantity" to Value.Int(12),
                        "gift" to Value.Bool(false),
                    ),
                ),
                ok(
                    listOf(
                        "id" to text("A-2004"),
                        "placed_at" to timestamp(1_794_994_380, 0, 0),
                        "customer" to text("C-102"),
                        "product" to text("Marker"),
                        "quantity" to Value.Int(2),
                    ),
                    listOf(EmptiedField("unit_price", "type"), EmptiedField("gift", "lookup")),
                ),
                missing(listOf("quantity"), listOf(EmptiedField("quantity", "type"))),
                missing(listOf("id")),
                missing(listOf("placed_at"), listOf(EmptiedField("placed_at", "timestamp"))),
                missing(listOf("quantity")),
                ok(
                    listOf(
                        "id" to text("A-2009"),
                        "placed_at" to timestamp(1_794_994_680, 0, 0),
                        "customer" to text("C-107"),
                        "product" to text("Folder"),
                        "quantity" to Value.Int(5),
                        "unit_price" to Value.Float(0.95),
                        "gift" to Value.Bool(true),
                    ),
                ),
                malformed("quoted field is not closed"),
                malformed("text follows a closing quote"),
            ),
        )
        assertEquals(listOf(5L, 2L, 4L, 0L), counts(statusCounts))
    }

    @Test
    fun strictRespFailsCsvRowsWithEmptiedFields() {
        val pipeline = orderExport(ORDER_EXPORT_YAML.replace("resp:\n", "resp:\n  strict: true\n"))
        val (responses, statusCounts) = pipeline.processBatch(lines(rows()))
        assertEquals(Response.Emptied(listOf(EmptiedField("unit_price", "type"), EmptiedField("gift", "lookup"))), responses[3])
        assertEquals(listOf(4L, 2L, 4L, 1L), counts(statusCounts))
    }

    @Test
    fun mapsCoalesceCandidatesReadFromNestedBodies() {
        val specs = specs(ORDER_BODIES)
        val parsed = assertNotNull(specs.parser).parse("""A-1|web|{"sku":"S-9","items":"B-7;C-3"}""")
        val mapped = assertNotNull(specs.mapper).map(assertIs<ParseResult.Ok>(parsed).record)
        assertEquals(text("B-7"), mapped.get("item"))
    }

    @Test
    fun processesApiResponsesOneRecordPerLine() {
        val pipeline = Pipeline.fromSpecs(specs(ORDER_API_YAML))

        val (responses, statusCounts) = pipeline.processBatch(lines(ORDER_API_NDJSON))

        assertResponses(
            responses,
            listOf(
                ok(
                    listOf(
                        "id" to text("A-1001"),
                        "status" to text("paid"),
                        "customer" to text("C-100"),
                        "city" to text("Springfield"),
                        "first_sku" to text("S-1"),
                        "first_quantity" to Value.Int(2),
                        "total" to Value.Float(25.5),
                        "paid" to Value.Bool(true),
                        "created_at" to timestamp(1_794_994_200, 0, 0),
                        "coupon" to text("WELCOME"),
                    ),
                ),
                ok(
                    listOf(
                        "id" to text("A-1002"),
                        "status" to text("on hold"),
                        "customer" to text("C-101"),
                        "first_sku" to text("S-3"),
                        "first_quantity" to Value.Int(1),
                        "total" to Value.Float(40.0),
                        "paid" to Value.Bool(false),
                        "created_at" to timestamp(1_794_995_110, 0, 32_400),
                    ),
                ),
                ok(
                    listOf(
                        "id" to text("A-1003"),
                        "status" to text("pending"),
                        "customer" to text("C-102"),
                        "total" to Value.Float(12.5),
                        "paid" to Value.Bool(false),
                        "created_at" to timestamp(1_794_996_000, 250_000_000, 0),
                        "coupon" to text(""),
                    ),
                ),
                ok(
                    listOf(
                        "id" to text("A-1004"),
                        "status" to text("paid"),
                        "customer" to text("C-103"),
                        "first_sku" to text("S-4"),
                        "total" to Value.Float(9.99),
                        "created_at" to timestamp(1_794_999_600, 0, 0),
                    ),
                    listOf(EmptiedField("first_quantity", "type"), EmptiedField("paid", "type")),
                ),
                missing(listOf("total")),
                missing(listOf("id", "created_at"), listOf(EmptiedField("created_at", "type"))),
                anyMalformed(),
                anyMalformed(),
                anyMalformed(),
            ),
        )
        assertEquals(listOf(4L, 3L, 2L, 0L), counts(statusCounts))
    }

    @Test
    fun runsLayerSpecsBuiltWithoutConfiguration() {
        val schema =
            OutputSchema
                .builder("order", 1)
                .field(Field("id", Type.STRING).required())
                .field(Field("amount", Type.FLOAT))
                .build()
        val parser =
            ParserSpec
                .builder(Format.Kv(' ', '='))
                .field("id", "id")
                .field("amount", "amount")
                .build()
        val pipeline = Pipeline(parser, MapperSpec.builder(schema).build(), RespSpec.builder(schema).build())

        val ok = assertIs<Response.Ok>(pipeline.process("id=A-1 amount=12.5"))
        assertEquals(Value.Float(12.5), ok.mapped.get("amount"))
        assertEquals(missing(listOf("id")), pipeline.process("amount=3"))
        assertIs<Response.Malformed>(pipeline.process("=3"))
    }

    @Test
    fun contextReferenceReachesEveryProcessingMethod() {
        val schema = OutputSchema.builder("order", 1).field(Field("ordered_at", Type.TIMESTAMP).required()).build()
        val parser = ParserSpec.builder(Format.Delimited(',')).field("at", "0").build()
        val mapper =
            MapperSpec
                .builder(schema)
                .rule(
                    Rule("ordered_at", "at").timestampWith(
                        listOf("[month repr:short] [day padding:space] [hour]:[minute]:[second]"),
                        TimestampDefaults(),
                    ),
                ).build()
        val pipeline = Pipeline(parser, mapper, RespSpec.builder(schema).build())
        val newYear = 1_704_067_200L
        val context = Context.withReference(Timestamp.of(newYear + 30, 0, 0)!!)
        val lines = listOf("Dec 31 23:59:50", "Jan  1 00:00:20")
        val expected = listOf(newYear - 10, newYear + 20).map { ok(listOf("ordered_at" to timestamp(it, 0, 0))) }

        assertEquals(expected, lines.map { pipeline.processWith(it, context) })
        assertEquals(expected, pipeline.processBatchWith(lines, context).first)
        assertEquals(expected, pipeline.processIter(lines, context).toList())
        assertEquals(expected, lines.map { pipeline.explainWith(it, context).first })
        assertEquals(missing(listOf("ordered_at"), listOf(EmptiedField("ordered_at", "timestamp"))), pipeline.process(lines[0]))
    }

    private companion object {
        const val HEADER = "id,placed_at,customer,product,quantity,unit_price,gift,note\n"
    }
}
