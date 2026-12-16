package io.github.charminggroot.moldette

import com.fasterxml.jackson.core.JsonFactory
import com.fasterxml.jackson.core.JsonToken
import io.github.charminggroot.moldette.config.Config
import io.github.charminggroot.moldette.config.LoadException
import io.github.charminggroot.moldette.config.Registry
import io.github.charminggroot.moldette.core.Context
import io.github.charminggroot.moldette.core.Timestamp
import io.github.charminggroot.moldette.framing.FrameException
import io.github.charminggroot.moldette.framing.FramerBuilder
import io.github.charminggroot.moldette.framing.InvalidBytes
import io.github.charminggroot.moldette.parser.HeaderResult
import io.github.charminggroot.moldette.spec.JsonResponse
import java.io.File
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertIs
import kotlin.test.assertTrue
import kotlin.test.fail

/**
 * Runs the cases of `specification/conformance/`, which every implementation of moldette
 * runs; the format is described in `specification/conformance/README.md`.
 */
class ConformanceTest {
    @Test
    fun everyCaseRespondsAsExpected() {
        val cases = File(CASES).listFiles()?.filter(File::isDirectory)?.sortedBy(File::getName).orEmpty()
        assertTrue(cases.isNotEmpty(), "no case was found")
        for (case in cases) runCase(case)
    }

    private fun runCase(case: File) {
        val name = case.name
        val options = options(case)
        val pipeline = pipeline(case)
        val context =
            options["reference_time"]?.let { text ->
                Context.withReference(Timestamp.parseRfc3339(text) ?: fail("$name: reference_time `$text` is not RFC 3339"))
            } ?: Context()
        val records = records(options, file(case, "input").readBytes(), name)
        val header = if (pipeline.hasHeader) 1 else 0
        for (record in records.take(header)) assertIs<HeaderResult.Ok>(pipeline.checkHeader(record), name)
        val actual =
            records.drop(header).mapIndexed { index, raw ->
                JsonResponse(pipeline.processWith(raw, context)).record(index + header + 1L).toJson()
            }
        val expected = File(case, "expected.ndjson").readText().lines().dropLastWhile { it.isEmpty() }
        actual.zip(expected).forEachIndexed { index, (actual, expected) ->
            val record = index + 1
            // The reason of a malformed record is not compared; see #158.
            if (isMalformed(expected)) {
                assertTrue(isMalformed(actual), "$name: record $record: $actual")
            } else {
                assertEquals(expected, actual, "$name: record $record")
            }
        }
        assertEquals(expected.size, actual.size, "$name: number of responses")
    }

    private fun options(case: File): Map<String, String> {
        val file = File(case, "case.json")
        if (!file.exists()) return emptyMap()
        val options = LinkedHashMap<String, String>()
        FACTORY.createParser(file).use { parser ->
            check(parser.nextToken() == JsonToken.START_OBJECT) { "${case.name}: case.json is not an object" }
            while (parser.nextToken() == JsonToken.FIELD_NAME) {
                val key = parser.currentName()
                assertTrue(key in OPTIONS, "${case.name}: unknown case.json key `$key`")
                check(parser.nextToken() == JsonToken.VALUE_STRING) { "${case.name}: $key is not a string" }
                options[key] = parser.text
            }
        }
        return options
    }

    private fun pipeline(case: File): Pipeline {
        val path = file(case, "config")
        val text = path.readText()
        try {
            val config = if (path.extension == "json") Config.fromJson(text) else Config.fromYaml(text)
            assertTrue(!config.check().hasErrors(), "${case.name}: the configuration has errors")
            return Pipeline.fromSpecs(config.build(Registry()))
        } catch (err: LoadException) {
            fail("${case.name}: ${err.message}")
        }
    }

    private fun records(
        options: Map<String, String>,
        input: ByteArray,
        name: String,
    ): List<String> {
        val framer =
            when (val records = options["records"] ?: "lines") {
                "lines" -> FramerBuilder.lines()
                "json" -> FramerBuilder.json()
                "multiline" -> FramerBuilder.multiline(options["record_start"] ?: fail("$name: record_start for multiline records"))
                else -> fail("$name: unknown records `$records`")
            }.invalidBytes(
                when (val invalidBytes = options["invalid_bytes"] ?: "error") {
                    "error" -> InvalidBytes.ERROR
                    "replace" -> InvalidBytes.REPLACE
                    else -> fail("$name: unknown invalid_bytes `$invalidBytes`")
                },
            ).let { builder -> options["encoding"]?.let { builder.encoding(it) } ?: builder }
                .build()
        val records = ArrayList<String>()
        try {
            framer.push(input) { records.add(it) }
            framer.finish { records.add(it) }
        } catch (err: FrameException) {
            fail("$name: ${err.message}")
        }
        return records
    }

    /** The one file of a case whose name without extension is `stem`. */
    private fun file(
        case: File,
        stem: String,
    ): File {
        val found = case.listFiles()?.filter { it.nameWithoutExtension == stem }.orEmpty()
        return found.singleOrNull() ?: fail("${case.name}: ${found.size} `$stem` files instead of one")
    }

    private fun isMalformed(response: String): Boolean = response.startsWith("""{"status":"malformed"""")

    private companion object {
        const val CASES = "../../specification/conformance"
        val OPTIONS = setOf("records", "record_start", "invalid_bytes", "encoding", "reference_time")
        val FACTORY = JsonFactory()
    }
}
