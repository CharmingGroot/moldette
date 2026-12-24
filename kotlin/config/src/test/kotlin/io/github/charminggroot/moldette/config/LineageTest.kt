package io.github.charminggroot.moldette.config

import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFailsWith
import kotlin.test.assertNotNull
import kotlin.test.assertNull
import kotlin.test.assertTrue

class LineageTest {
    private data class Read(
        val field: String,
        val isFallback: Boolean,
        val origin: List<Pair<String, String>>,
    )

    private fun traced(
        lineage: Lineage,
        name: String,
    ): Triple<LineageSource, List<Read>, List<String>> {
        val field = assertNotNull(lineage.field(name))
        val reads = field.reads.map { read -> Read(read.field, read.isFallback, read.origin.map { it.format to it.path }) }
        return Triple(field.source, reads, field.ops)
    }

    private fun lineageYaml(
        text: String,
        registry: Registry,
    ): Lineage = assertNotNull(buildYaml(text, registry).lineage)

    @Test
    fun tracesAccessLogFieldsToRegexGroups() {
        val lineages =
            listOf(Config.fromYaml(fixture("nginx_access.yaml")), Config.fromJson(fixture("nginx_access.json"))).map {
                assertNotNull(it.build(Registry()).lineage)
            }
        assertEquals(lineages[0], lineages[1])
        val lineage = lineages[0]
        assertEquals("access" to 1L, lineage.schema to lineage.version)
        assertEquals(
            listOf(
                "client",
                "time",
                "method",
                "path",
                "http_version",
                "status",
                "status_class",
                "bytes",
                "user_agent",
                "referer",
                "site",
            ),
            lineage.fields.map { it.name },
        )
        val group = { name: String -> listOf("regex" to name) }
        assertEquals(
            Triple(
                LineageSource.From,
                listOf(Read("forwarded_for", false, group("forwarded_for")), Read("remote_addr", true, group("remote_addr"))),
                listOf("split", "trim"),
            ),
            traced(lineage, "client"),
        )
        assertEquals(
            Triple(LineageSource.From, listOf(Read("status", false, group("status"))), listOf("extract", "lookup")),
            traced(lineage, "status_class"),
        )
        assertEquals(
            Triple(LineageSource.SameName, listOf(Read("referer", false, group("referer"))), emptyList()),
            traced(lineage, "referer"),
        )
        assertEquals(Triple(LineageSource.Constant("web-01"), emptyList(), emptyList()), traced(lineage, "site"))
        assertNull(lineage.field("host"))
    }

    @Test
    fun tracesEachFieldATemplateNamesOnce() {
        val lineage =
            lineageYaml(
                """schemas:
  - name: order
    version: 1
    fields:
      - {name: id, type: string}
parser:
  format: delimited
  delimiter: "|"
  fields: {region: "0", number: "1"}
mapper:
  schema: {name: order, version: 1}
  rules:
    - {target: id, template: "{region}-{number}/{region}", fallback: number}
""",
                Registry(),
            )
        assertEquals(
            Triple(
                LineageSource.Template("{region}-{number}/{region}"),
                listOf(
                    Read("region", false, listOf("delimited" to "0")),
                    Read("number", false, listOf("delimited" to "1")),
                    Read("number", true, listOf("delimited" to "1")),
                ),
                emptyList<String>(),
            ),
            traced(lineage, "id"),
        )
    }

    @Test
    fun tracesCoalesceCandidatesThroughBodiesToTheHeader() {
        val lineage =
            lineageYaml(
                """schemas:
  - name: order
    version: 1
    fields:
      - {name: id, type: string}
      - {name: item, type: string}
parser:
  format: delimited
  delimiter: "|"
  fields: {id: "0"}
  bodies:
    - path: "2"
      format: json
      fields: {sku: /sku, note: /note}
      bodies:
        - path: /items
          format: delimited
          delimiter: ";"
          fields: {first_item: "0"}
mapper:
  schema: {name: order, version: 1}
  rules:
    - {target: item, coalesce: [first_item, sku, note], fallback: id, via: [trim]}
""",
                Registry(),
            )
        val body = "delimited" to "2"
        assertEquals(
            Triple(
                LineageSource.Coalesce,
                listOf(
                    Read("first_item", false, listOf(body, "json" to "/items", "delimited" to "0")),
                    Read("sku", false, listOf(body, "json" to "/sku")),
                    Read("note", false, listOf(body, "json" to "/note")),
                    Read("id", true, listOf("delimited" to "0")),
                ),
                listOf("trim"),
            ),
            traced(lineage, "item"),
        )
    }

    @Test
    fun tracesFieldsWithoutRulesByExplicitRules() {
        val optional = NO_RULES.replace(", required: true", "")
        val sameName = lineageYaml(optional, Registry())
        assertEquals(Triple(LineageSource.SameName, listOf(Read("id", false, emptyList())), emptyList()), traced(sameName, "id"))
        assertEquals(
            Triple(LineageSource.SameName, listOf(Read("amount", false, listOf("kv" to "amount"))), emptyList()),
            traced(sameName, "amount"),
        )

        val explicit = "$optional  explicit_rules: true\n  rules: [{target: amount, from: amount}]\n"
        val lineage = lineageYaml(explicit, Registry())
        assertEquals(listOf(LineageSource.Absent, LineageSource.Absent, LineageSource.From), lineage.fields.map { it.source })
        assertTrue(assertNotNull(lineage.field("id")).reads.isEmpty())
    }

    @Test
    fun tracesCallerDefinedOpsAndFormatsByTheirConfiguredNames() {
        val lineage = lineageYaml(FIXED_ORDERS, registry())
        val column = { index: String -> listOf("fixed_width" to index) }
        assertEquals(
            Triple(LineageSource.From, listOf(Read("order_id", false, column("0"))), listOf("pad")),
            traced(lineage, "order_id"),
        )
        assertEquals(
            Triple(LineageSource.From, listOf(Read("status", false, column("1"))), listOf("relabel", "upper")),
            traced(lineage, "status"),
        )
        assertEquals(
            Triple(LineageSource.SameName, listOf(Read("amount", false, column("2"))), emptyList()),
            traced(lineage, "amount"),
        )
    }

    @Test
    fun tracesFromTheConfigurationWithoutARegistry() {
        val config = Config.fromYaml(FIXED_ORDERS)
        assertEquals(lineageYaml(FIXED_ORDERS, registry()), config.lineage())
        assertFailsWith<LoadException> { config.build(Registry()) }
    }

    @Test
    fun tracesOnlyWithAMapperSection() {
        val withoutMapper = "${ORDER_SCHEMA}parser: {format: json, fields: {id: /id}}\n"
        assertNull(buildYaml(withoutMapper, Registry()).lineage)

        val withoutParser = "${ORDER_SCHEMA}mapper:\n  schema: {name: order, version: 1}\n  rules:\n    - {target: id, from: order_no}\n"
        assertEquals(
            Triple(LineageSource.From, listOf(Read("order_no", false, emptyList())), emptyList()),
            traced(lineageYaml(withoutParser, Registry()), "id"),
        )
    }

    @Test
    fun tracesTheReadsAndOpsOfEachCandidate() {
        val rule =
            """
            |    - target: amount
            |      candidates:
            |        - {from: total, via: [trim, {split: {separator: "/", index: 0}}]}
            |        - template: "{whole}.{cents}"
            |      via: [empty_as_none]
            |
            """.trimMargin()
        val config = "${ORDER_SCHEMA}mapper:\n  schema: {name: order, version: 1}\n  rules:\n$rule"
        val field = assertNotNull(lineageYaml(config, Registry()).field("amount"))
        val source = field.source as LineageSource.Candidates
        assertEquals(
            listOf(
                Triple(LineageSource.From, listOf("total"), listOf("trim", "split")),
                Triple(LineageSource.Template("{whole}.{cents}"), listOf("whole", "cents"), emptyList()),
            ),
            source.candidates.map { candidate -> Triple(candidate.source, candidate.reads.map { it.field }, candidate.ops) },
        )
        assertEquals(listOf("total", "whole", "cents"), field.reads.map { it.field })
        assertEquals(listOf("empty_as_none"), field.ops)
    }

    @Test
    fun recordsTheDefaultOfARule() {
        val config = "${ORDER_SCHEMA}mapper:\n  schema: {name: order, version: 1}\n  rules:\n    - {target: amount, from: total, default: '0'}\n"
        val lineage = lineageYaml(config, Registry())
        assertEquals("0", lineage.field("amount")?.default)
        assertNull(lineage.field("id")?.default)
    }
}
