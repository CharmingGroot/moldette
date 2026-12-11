package io.github.charminggroot.moldette.config

import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertNotEquals
import kotlin.test.assertTrue

class DigestTest {
    private fun digestYaml(text: String): String = buildYaml(text, Registry()).digest

    @Test
    fun digestsEqualConfigurationsAlikeInYamlAndJson() {
        val digest = digestYaml(CSV_ORDERS)
        assertEquals("sha256:9d8d0ccb10f3886678daef777c57c53fdd6c944847528f7f2c24e7b3f4953589", digest)

        val rewritten = """# Orders exported as CSV.
resp: {strict: false, schema: {version: 1, name: order}}
mapper:
  rules:
    - via:
        - trim
      from: amount
      target: amount
  schema: {version: 1, name: order}
parser: {fields: {id: 0, amount: 1}, delimiter: ",", format: delimited}
schemas:
  - fields:
      - {type: string, required: true, name: id}
      - {name: amount, type: float, required: false}
    version: 1
    name: order
"""
        assertEquals(digest, digestYaml(rewritten))

        val json =
            Config.fromJson(
                """{"schemas":[{"name":"order","version":1,"fields":[{"name":"id","type":"string","required":true},""" +
                    """{"name":"amount","type":"float"}]}],"parser":{"format":"delimited","delimiter":",",""" +
                    """"fields":{"id":"0","amount":"1"}},"mapper":{"schema":{"name":"order","version":1},""" +
                    """"rules":[{"target":"amount","from":"amount","via":["trim"]}]},"resp":{"schema":{"name":"order","version":1}}}""",
            )
        assertEquals(digest, json.build(Registry()).digest)

        val fixtures =
            listOf(Config.fromYaml(fixture("nginx_access.yaml")), Config.fromJson(fixture("nginx_access.json"))).map {
                it.build(Registry()).digest
            }
        assertEquals(fixtures[0], fixtures[1])
        assertEquals("sha256:0e917a525079ecb2b61693a816a48e96c19a6240f772c052b2683dd681e8163f", fixtures[0])
        assertNotEquals(digest, fixtures[0])
    }

    @Test
    fun digestsConfigurationsThatDifferDifferently() {
        val variants =
            listOf(
                CSV_ORDERS,
                CSV_ORDERS.replace("delimiter: \",\"", "delimiter: \";\""),
                CSV_ORDERS.replace("type: float", "type: string"),
                CSV_ORDERS.replace(", required: true", ""),
                CSV_ORDERS.replace("via: [trim]", "via: [trim, empty_as_none]"),
                CSV_ORDERS.replace("{id: \"0\", amount: \"1\"}", "{amount: \"1\", id: \"0\"}"),
                CSV_ORDERS.replace(
                    "      - {name: id, type: string, required: true}\n      - {name: amount, type: float}\n",
                    "      - {name: amount, type: float}\n      - {name: id, type: string, required: true}\n",
                ),
                "$CSV_ORDERS  strict: true\n",
                CSV_ORDERS.replace("via: [trim]", "via: [{timestamp: {formats: ['[day]']}}]"),
                CSV_ORDERS.replace("via: [trim]", "via: [{timestamp: {formats: ['[day]'], year: 2023}}]"),
                CSV_ORDERS.replace("via: [trim]", "via: [{timestamp: {formats: ['[day]'], offset: '+09:00'}}]"),
                CSV_ORDERS.replace("via: [trim]", "via: [{timestamp: {formats: ['[day]'], time_zone: Asia/Seoul}}]"),
                CSV_ORDERS.replace("via: [trim]", "via: [{timestamp: {formats: ['[day]'], year: 2023, time_zone: Asia/Seoul}}]"),
                CSV_ORDERS.replace("from: amount, via: [trim]", "template: '{amount}'"),
                CSV_ORDERS.replace("from: amount, via: [trim]", "template: '{amount}', default: '0'"),
                CSV_ORDERS.replace("from: amount, via: [trim]", "constant: '{amount}'"),
                CSV_ORDERS.replace("via: [trim]", "via: [lowercase]"),
                CSV_ORDERS.replace("via: [trim]", "via: [uppercase]"),
                CSV_ORDERS.replace("via: [trim]", "via: [{replace: {pattern: a, with: b}}]"),
                CSV_ORDERS.replace("via: [trim]", "via: [{replace: {pattern: b, with: a}}]"),
                CSV_ORDERS.replace("via: [trim]", "via: [{lookup: {table: {a: b}}}]"),
                CSV_ORDERS.replace("via: [trim]", "via: [{lookup: {table: {a: b}, default: c}}]"),
                CSV_ORDERS.replace("via: [trim]", "via: [{lookup: {table: {a: b}, keep_unmatched: true}}]"),
                CSV_ORDERS.replace("via: [trim]", "via: [{classify: {rules: [{pattern: a, value: b}]}}]"),
                CSV_ORDERS.replace("via: [trim]", "via: [{classify: {rules: [{pattern: a, value: b}], default: c}}]"),
                CSV_ORDERS.replace("via: [trim]", "via: [{classify: {rules: [{pattern: a, value: b}, {pattern: c, value: d}]}}]"),
                CSV_ORDERS.replace("via: [trim]", "via: [{classify: {rules: [{pattern: c, value: d}, {pattern: a, value: b}]}}]"),
                CSV_ORDERS.replace("type: float", "type: float, list: true").replace("via: [trim]", "via: [{split: {separator: '-'}}]"),
                CSV_ORDERS.replace("via: [trim]", "via: [{split: {separator: '-', index: 0}}]"),
                CSV_ORDERS.replace("type: float", "type: float, list: true"),
                CSV_ORDERS.replace("type: float", "type: float, list: true, max_items: 4"),
                CSV_ORDERS.replace("type: float", "type: int"),
                CSV_ORDERS.replace("via: [trim]", "via: [trim], default: '0'"),
                CSV_ORDERS.replace("delimiter: \",\"", "delimiter: \",\"\n  none_values: [\"-\"]"),
                CSV_ORDERS.replace("delimiter: \",\"", "delimiter: \",\"\n  none_values: [\"\"]"),
                CSV_ORDERS.replace("via: [trim]", "via: [trim], default: '1'"),
            )
        val digests = variants.map(::digestYaml).toSet()
        assertEquals(variants.size, digests.size)
        for (digest in digests) {
            val hex = digest.removePrefix("sha256:")
            assertEquals(64, hex.length)
            assertTrue(hex.all { it in '0'..'9' || it in 'a'..'f' })
        }
    }

    private companion object {
        const val CSV_ORDERS = """schemas:
  - name: order
    version: 1
    fields:
      - {name: id, type: string, required: true}
      - {name: amount, type: float}
parser:
  format: delimited
  delimiter: ","
  fields: {id: "0", amount: "1"}
mapper:
  schema: {name: order, version: 1}
  rules:
    - {target: amount, from: amount, via: [trim]}
resp:
  schema: {name: order, version: 1}
"""
    }
}
