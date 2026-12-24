package io.github.charminggroot.moldette.config

import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFailsWith
import kotlin.test.assertTrue

class PositionsTest {
    private val orders =
        """
        schemas:
          - name: order
            version: 1
            fields:
              - {name: id, type: string}
              - {name: total, type: float}
        parser:
          format: json
          fields: {id: /id, total: /total}
        mapper:
          schema: {name: order, version: 1}
          rules:
            - {target: total, from: total, via: [trim, {extract: {pattern: '^(.+)$'}}]}
        """.trimIndent() + "\n"

    @Test
    fun buildErrorsHaveThePositionOfTheNodeAtTheirPath() {
        for ((from, to, message) in listOf(
            Triple(
                "target: total",
                "target: amount",
                "mapper.rules[0].target: field `amount` is not in the output schema at line 13, column 16",
            ),
            Triple(
                "total: /total",
                "total: total",
                "parser.fields.total: path `total` is not valid at line 9, column 28; a path is a JSON Pointer, such as `/id`",
            ),
            Triple(
                "'^(.+)$'",
                "'^.+$'",
                "mapper.rules[0].via[1].extract.pattern: argument `extract.pattern` has pattern `^.+\$`: needs exactly one capture group; `(?:...)` groups without capturing at line 13, column 68",
            ),
            Triple("name: total,", "name: id,", "schemas[0].fields[1].name: field `id` is declared more than once at line 6, column 16"),
        )) {
            assertTrue(from in orders, from)
            assertEquals(message, buildError(orders.replaceFirst(from, to), Registry()).message)
        }
    }

    @Test
    fun keysWithADotOrABracketAreFoundByTheirPath() {
        val err = buildError(orders.replaceFirst("{id: /id,", "{a.b: /id, id: /id, 'x[0]': id,"), Registry())
        assertEquals("parser.fields.x[0]" to (9 to 39), err.path to err.position?.let { it.line to it.column })
    }

    @Test
    fun jsonConfigurationsHaveNoPositions() {
        val config = Config.fromJson("""{"parser": {"format": "json", "fields": {"id": "id"}}}""")
        val err = assertFailsWith<LoadException> { config.build(Registry()) }
        assertEquals("parser.fields.id" to null, err.path to err.position)
    }
}
