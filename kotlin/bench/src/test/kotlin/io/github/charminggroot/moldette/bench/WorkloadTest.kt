package io.github.charminggroot.moldette.bench

import io.github.charminggroot.moldette.config.Config
import io.github.charminggroot.moldette.config.Registry
import io.github.charminggroot.moldette.core.FieldRecord
import io.github.charminggroot.moldette.core.Response
import io.github.charminggroot.moldette.parser.ParseResult
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertIs
import kotlin.test.assertNotNull
import kotlin.test.assertTrue

class WorkloadTest {
    @Test
    fun paddedRecordsReachTheirSize() {
        for (workload in Workload.entries) {
            assertTrue(workload.raw(7, Size.SMALL).length < 300)
            assertEquals(10 shl 10, workload.raw(7, Size.MEDIUM).length)
            assertEquals(1 shl 20, workload.raw(7, Size.LARGE).length)
        }
    }

    @Test
    fun batchesReachTheirTotalSize() {
        for (workload in Workload.entries) {
            val bytes = BATCHES[0].second
            val records = batch(workload, bytes)
            val total = records.sumOf { it.length }
            assertTrue(total >= bytes && total - records.last().length < bytes)
        }
    }

    private fun sorted(record: FieldRecord): List<Pair<String, String>> = record.fields.sortedBy { it.first }

    @Test
    fun layerSpecsTurnEachRepresentationIntoTheNext() {
        for (workload in Workload.entries) {
            val parser = parserSpec(workload)
            val mapper = mapperSpec(workload)
            val resp = respSpec(workload)
            val pipeline = pipeline(workload)
            for (size in Size.entries) {
                for (i in size.indices) {
                    val raw = workload.raw(i, size)
                    val parsed = assertIs<ParseResult.Ok>(parser.parse(raw)).record
                    assertEquals(sorted(workload.fields(i, size)), sorted(parsed), "$workload $size $i")
                    val expected = workload.mapped(i, size)
                    val mapped = mapper.map(workload.fields(i, size))
                    assertEquals(expected.values.sortedBy { it.first }, mapped.values.sortedBy { it.first }, "$workload $size $i")
                    assertEquals(Response.Ok(expected), resp.respond(expected))
                    val ok = assertIs<Response.Ok>(pipeline.process(raw))
                    assertEquals(expected.values.sortedBy { it.first }, ok.mapped.values.sortedBy { it.first }, "$workload $size $i")
                }
            }
        }
    }

    @Test
    fun everyConfigurationBuildsAndYamlAndJsonAgree() {
        val texts = configTexts()
        assertEquals(4 + WIDE_SIZES.size, texts.size)
        for (text in texts) {
            val specs = Config.fromYaml(text.yaml).build(Registry())
            assertTrue(specs.parser != null && specs.mapper != null && specs.resp != null)
            text.json?.let { assertEquals(specs.digest, Config.fromJson(it).build(Registry()).digest) }
        }
        assertNotNull(texts.last().json)
    }

    @Test
    fun schemasHaveEveryFieldName() {
        for (width in WIDTHS) {
            val schema = wideSchema(width)
            assertTrue(fieldNames(width).all { schema.field(it) != null })
        }
    }
}
