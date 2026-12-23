package io.github.charminggroot.moldette.config

import com.fasterxml.jackson.core.JsonFactory
import com.fasterxml.jackson.core.JsonParser
import com.fasterxml.jackson.core.JsonToken
import io.github.charminggroot.moldette.core.Response
import io.github.charminggroot.moldette.parser.ParseResult
import io.github.charminggroot.moldette.spec.JsonResponse
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertNotNull
import kotlin.test.assertTrue
import kotlin.test.fail

/**
 * Runs the examples of the user documentation. Every configuration block
 * must build, and the responses after an input block must match. Shell,
 * Rust, Kotlin and plain text blocks are left alone, and so are example
 * records, which only the `moldette` command reads (#326).
 */
class DocsTest {
    private class Block(
        val info: String,
        val line: Int,
        val text: String,
    )

    private fun blocks(document: String): List<Block> {
        val blocks = ArrayList<Block>()
        var open: Triple<String, Int, StringBuilder>? = null
        document.lines().forEachIndexed { index, line ->
            val current = open
            when {
                current == null && line.startsWith("```") -> open = Triple(line.removePrefix("```"), index + 1, StringBuilder())
                current != null && line == "```" -> {
                    blocks.add(Block(current.first, current.second, current.third.toString()))
                    open = null
                }
                current != null -> current.third.append(line).append('\n')
            }
        }
        assertTrue(open == null, "a code block is not closed")
        return blocks
    }

    private fun respond(
        specs: Specs,
        raw: String,
        record: Long,
    ): Any? {
        val parser = assertNotNull(specs.parser)
        val mapper = assertNotNull(specs.mapper)
        val resp = assertNotNull(specs.resp)
        val response =
            when (val parsed = parser.parse(raw)) {
                is ParseResult.Ok -> resp.respond(mapper.map(parsed.record))
                is ParseResult.Malformed -> Response.Malformed(parsed.malformed)
            }
        return tree(JsonResponse(response).record(record).toJson())
    }

    @Test
    fun documentedExamplesBuildAndRespondAsShown() {
        val outputs = DOCUMENTS.sumOf { runExamples(it, repositoryFile(it)) }
        assertTrue(outputs > 0, "no example was run")
    }

    /** Runs the examples of one document and returns how many outputs matched. */
    private fun runExamples(
        path: String,
        document: String,
    ): Int {
        var specs: Specs? = null
        var input: String? = null
        var outputs = 0
        for (block in blocks(document)) {
            val at = "$path:${block.line}"
            when (block.info) {
                "yaml", "json config" -> {
                    specs =
                        try {
                            val config = if (block.info == "yaml") Config.fromYaml(block.text) else Config.fromJson(block.text)
                            config.build(Registry())
                        } catch (err: LoadException) {
                            fail("$at: ${err.message}")
                        }
                    input = null
                }
                "text input" -> {
                    assertNotNull(specs, "$at: an input needs a configuration")
                    input = block.text
                }
                "json output" -> {
                    val built = assertNotNull(specs, "configuration before the output")
                    val records = input ?: fail("$at: no input")
                    input = null
                    val expected = block.text.lines().filter { it.isNotEmpty() }.map(::tree)
                    val actual = records.lines().filter { it.isNotEmpty() }.mapIndexed { index, raw -> respond(built, raw, index + 1L) }.drop(if (built.parser?.hasHeader == true) 1 else 0)
                    assertEquals(expected, actual, at)
                    outputs++
                }
                in UNCHECKED -> {}
                else -> fail("$at: code block `${block.info}` is not checked")
            }
        }
        return outputs
    }

    /**
     * A JSON value as maps with sorted keys, lists, texts, numbers and
     * booleans, compared as serde_json compares values. The `reason` of a
     * malformed response is left out, as the readers word it differently (#158).
     */
    private fun tree(json: String): Any? {
        val value = FACTORY.createParser(json).use { value(it, it.nextToken()) }
        if (value is MutableMap<*, *> && value["status"] == "malformed") value.remove("reason")
        return value
    }

    private fun value(
        parser: JsonParser,
        token: JsonToken,
    ): Any? =
        when (token) {
            JsonToken.START_OBJECT -> {
                val members = sortedMapOf<String, Any?>()
                while (parser.nextToken() == JsonToken.FIELD_NAME) {
                    val name = parser.currentName()
                    members[name] = value(parser, parser.nextToken())
                }
                members
            }
            JsonToken.START_ARRAY -> {
                val items = ArrayList<Any?>()
                while (true) {
                    val item = parser.nextToken()
                    if (item == JsonToken.END_ARRAY) break
                    items.add(value(parser, item))
                }
                items
            }
            JsonToken.VALUE_STRING -> parser.text
            JsonToken.VALUE_NUMBER_INT -> parser.bigIntegerValue
            JsonToken.VALUE_NUMBER_FLOAT -> parser.doubleValue
            JsonToken.VALUE_TRUE -> true
            JsonToken.VALUE_FALSE -> false
            else -> null
        }

    private companion object {
        val FACTORY = JsonFactory()

        val DOCUMENTS =
            listOf(
                "docs/CONFIGURATION.md",
                "README.md",
                "README.ko.md",
                "docs/TROUBLESHOOTING.md",
                "docs/SIDECAR.md",
                "plugins/moldette/skills/moldette/SKILL.md",
            )

        /** Blocks that show commands, code or messages rather than examples to run. */
        val UNCHECKED = setOf("bash", "kotlin", "rust", "text", "yaml examples")
    }
}
