package io.github.charminggroot.moldette.config

import io.github.charminggroot.moldette.core.FieldRecord
import io.github.charminggroot.moldette.core.PatternErrorKind
import io.github.charminggroot.moldette.core.SpecException
import io.github.charminggroot.moldette.core.Value
import io.github.charminggroot.moldette.mapper.Comparison
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertNotEquals
import kotlin.test.assertTrue

class ConditionsTest {
    private val paymentsYaml =
        """
        schemas:
          - name: payment
            version: 1
            fields:
              - {name: id, type: string, required: true}
              - {name: amount, type: float}
              - {name: retry_after, type: int}
              - {name: tags, type: string, list: true}
        parser:
          format: json
          fields:
            id: /id
            kind: /kind
            status: /status
            refunded: /refund/amount
            charged: /charge/amount
            retry: /retry_after
            tags: /tags/-
        mapper:
          schema: {name: payment, version: 1}
          rules:
            - {target: amount, from: refunded, when: {field: kind, equals: refund}}
            - {target: amount, from: charged, when: {field: kind, in: [charge, capture]}}
            - {target: amount, constant: "0"}
            - {target: retry_after, from: retry, when: {field: status, matches: "^5"}}
            - {target: tags, from: tags, when: {field: tags, exists: true}}
        resp:
          schema: {name: payment, version: 1}
        """.trimIndent() + "\n"

    private fun payments(rules: String): String =
        paymentsYaml.substringBefore("  rules:\n") + "  rules:\n" + rules + "resp:\n  schema: {name: payment, version: 1}\n"

    @Test
    fun readsTheConditionOfARuleFromYamlAndJson() {
        val yaml = Config.fromYaml(paymentsYaml)
        val rules = yaml.mapper!!.rules
        assertEquals(
            listOf(
                "amount" to ("kind" to TestEntry.Equals("refund")),
                "amount" to ("kind" to TestEntry.In(listOf("charge", "capture"))),
                "amount" to null,
                "retry_after" to ("status" to TestEntry.Matches("^5")),
                "tags" to ("tags" to TestEntry.Exists(true)),
            ),
            rules.map { rule -> rule.target to (rule.condition as ConditionEntry.Test?)?.let { it.field to it.test } },
        )
        assertEquals(SourceEntry.Constant("0"), rules[2].source)

        val json =
            Config.fromJson(
                """{"mapper": {"schema": {"name": "payment", "version": 1}, "rules": [
                {"target": "amount", "from": "refunded", "when": {"field": "kind", "equals": "refund"}},
                {"target": "amount", "from": "charged", "when": {"field": "kind", "in": ["charge", "capture"]}},
                {"target": "amount", "constant": "0"},
                {"target": "retry_after", "from": "retry", "when": {"field": "status", "matches": "^5"}},
                {"target": "tags", "from": "tags", "when": {"field": "tags", "exists": true}}
                ]}}""",
            )
        assertEquals(yaml.mapper, json.mapper)
    }

    @Test
    fun rejectsAConditionWithoutAFieldOrWithOtherThanOneTest() {
        fun error(condition: String): Pair<LoadErrorKind, String> {
            val text =
                "mapper:\n  schema: {name: payment, version: 1}\n  rules:\n    - target: amount\n      from: charged\n      when: $condition\n"
            val err = yamlError(text)
            return err.kind to err.path
        }
        val path = "mapper.rules[0].when"
        assertEquals(LoadErrorKind.MissingOneOf(listOf("field", "all", "any")) to path, error("{equals: refund}"))
        assertEquals(LoadErrorKind.MissingOneOf(listOf("equals", "in", "matches", "exists", "gt", "gte", "lt", "lte")) to path, error("{field: kind}"))
        assertEquals(LoadErrorKind.ConflictingKeys("equals", "exists") to path, error("{field: kind, equals: refund, exists: true}"))
        assertEquals(LoadErrorKind.UnknownKey("equal") to path, error("{field: kind, equal: refund}"))
        for ((condition, first, second) in listOf(
            Triple("{field: amount, gte: 1, lt: 9}", "gte", "lt"),
            Triple("{field: kind, all: [{field: a, exists: true}]}", "field", "all"),
            Triple("{all: [{field: a, exists: true}], gt: 1}", "all", "gt"),
            Triple("{any: [{field: a, exists: true}], via: [trim]}", "any", "via"),
            Triple("{field: kind, via: [trim], exists: true}", "via", "exists"),
        )) {
            assertEquals(LoadErrorKind.ConflictingKeys(first, second) to path, error(condition), condition)
        }
        for (number in listOf("many", "'90'", "90%", "nan", ".inf", "1e999", "", "[1]")) {
            assertEquals(
                LoadErrorKind.TypeMismatch(ValueKind.NUMBER) to "$path.any[0].gt",
                error("{any: [{field: amount, gt: $number}]}"),
                number,
            )
        }
    }

    @Test
    fun mapsWithTheFirstRuleWhoseConditionHolds() {
        val specs = buildYaml(paymentsYaml, Registry())
        assertTrue(specs.report.diagnostics.isEmpty())
        val mapper = specs.mapper!!

        fun amount(vararg fields: Pair<String, String>): Pair<Value?, Value?> {
            val record = FieldRecord().apply { for ((name, value) in fields) insert(name, value) }
            val mapped = mapper.map(record)
            return mapped.get("amount") to mapped.get("retry_after")
        }
        assertEquals(Value.Float(5.5) to null, amount("kind" to "refund", "refunded" to "5.5", "charged" to "9"))
        assertEquals(Value.Float(9.0) to null, amount("kind" to "capture", "charged" to "9", "status" to "503"))
        assertEquals(Value.Float(0.0) to Value.Int(30), amount("kind" to "void", "status" to "503", "retry" to "30"))
        assertEquals(Value.Float(0.0) to null, amount("status" to "200", "retry" to "30"))
    }

    @Test
    fun locatesSpecErrorsOfConditions() {
        val cases =
            listOf(
                Triple(
                    "    - {target: amount, constant: \"0\"}\n    - {target: id, from: id}\n" +
                        "    - {target: amount, from: charged, when: {field: kind, equals: charge}}\n",
                    SpecException.DuplicateRule("amount"),
                    "mapper.rules[2].target",
                ),
                Triple(
                    "    - {target: amount, from: refunded, when: {field: kind, equals: refund}}\n" +
                        "    - {target: amount, from: charged}\n    - {target: amount, constant: \"0\"}\n",
                    SpecException.DuplicateRule("amount"),
                    "mapper.rules[2].target",
                ),
                Triple(
                    "    - {target: amount, from: charged, when: {field: kind, in: []}}\n",
                    invalidArgument("when.in", ""),
                    "mapper.rules[0].when.in",
                ),
                Triple(
                    "    - {target: retry_after, from: retry, when: {field: status, matches: \"^5\"}}\n" +
                        "    - {target: amount, from: charged, when: {field: kind, matches: \"(\"}}\n",
                    SpecException.InvalidPattern("when.matches", "(", PatternErrorKind.SYNTAX),
                    "mapper.rules[1].when.matches",
                ),
            )
        for ((rules, error, path) in cases) {
            assertEquals(spec(error) to path, placed(buildError(payments(rules), Registry())), rules)
        }
        val err = buildError(payments("    - {target: amount, constant: \"0\"}\n    - {target: amount, from: charged}\n"), Registry())
        assertEquals("mapper.rules[1].target: field `amount` has a rule after a rule without `when` at line 23, column 16", err.message)
    }

    @Test
    fun checksTheFieldAConditionTests() {
        data class Located(
            val kind: DiagnosticKind,
            val severity: Severity,
            val path: String,
            val position: Pair<Int, Int>?,
        )

        fun report(rules: String): List<Located> =
            Config.fromYaml(payments(rules)).check().diagnostics.map {
                Located(it.kind, it.severity, it.path, it.position?.let { p -> p.line to p.column })
            }

        fun kinds(rules: String) = report(rules).map { it.kind to it.severity }

        fun unread(name: String) = DiagnosticKind.UnreadField(name) to Severity.WARNING
        val everyField =
            "    - {target: id, from: id}\n    - {target: amount, coalesce: [refunded, charged]}\n" +
                "    - {target: retry_after, from: retry}\n"
        assertEquals(listOf(unread("kind"), unread("status")), kinds(everyField))
        val tested = everyField + "    - {target: tags, from: tags, when: {field: kind, equals: refund}}\n"
        assertEquals(listOf(unread("status")), kinds(tested))

        val unknown = everyField + "    - {target: tags, from: tags, when: {field: knd, exists: false}}\n"
        assertEquals(
            Located(DiagnosticKind.UnknownSourceField("knd"), Severity.ERROR, "mapper.rules[3].when.field", 25 to 48),
            report(unknown).last(),
        )

        val list =
            "    - {target: id, from: id}\n    - {target: retry_after, from: retry}\n" +
                "    - {target: amount, constant: \"1\", when: {field: tags, matches: gift}}\n" +
                "    - {target: amount, coalesce: [refunded, charged]}\n" +
                "    - {target: tags, from: tags, when: {field: tags, exists: true}}\n"
        val found = report(list)
        assertEquals(
            Located(DiagnosticKind.ListSourceInCondition("amount", "tags"), Severity.ERROR, "mapper.rules[2].when.field", 24 to 53),
            found.last(),
        )
        assertEquals(1, found.count { it.severity == Severity.ERROR })
        assertEquals(
            "the condition of field `amount` tests the text of parser field `tags`, which gives a list",
            found.last().kind.message,
        )
    }

    @Test
    fun tracesEachRuleOfAFieldWithItsCondition() {
        val lineage = buildYaml(paymentsYaml, Registry()).lineage!!
        val traced =
            lineage.fields.map { field ->
                Triple(
                    field.name,
                    field.reads.map { it.field },
                    (field.condition as LineageCondition.Test?)?.let { condition -> Triple(condition.field, condition.test, condition.origin.map { it.path }) },
                )
            }
        assertEquals(
            listOf(
                Triple("id", listOf("id"), null),
                Triple("amount", listOf("refunded"), Triple("kind", TestEntry.Equals("refund"), listOf("/kind"))),
                Triple("amount", listOf("charged"), Triple("kind", TestEntry.In(listOf("charge", "capture")), listOf("/kind"))),
                Triple("amount", emptyList(), null),
                Triple("retry_after", listOf("retry"), Triple("status", TestEntry.Matches("^5"), listOf("/status"))),
                Triple("tags", listOf("tags"), Triple("tags", TestEntry.Exists(true), listOf("/tags/-"))),
            ),
            traced,
        )
        assertEquals("refunded", lineage.field("amount")!!.reads[0].field)
    }

    @Test
    fun digestsRulesThatDifferInTheirConditionDifferently() {
        fun digest(condition: String): String =
            buildYaml(payments("    - {target: amount, from: charged$condition}\n"), Registry()).digest
        val conditions =
            listOf(
                "",
                ", when: {field: kind, equals: charge}",
                ", when: {field: kind, equals: capture}",
                ", when: {field: status, equals: charge}",
                ", when: {field: kind, in: [charge]}",
                ", when: {field: kind, in: [charge, capture]}",
                ", when: {field: kind, matches: charge}",
                ", when: {field: kind, exists: true}",
                ", when: {field: kind, exists: false}",
            )
        val digests = conditions.map(::digest)
        for (i in digests.indices) {
            for (j in i + 1 until digests.size) assertNotEquals(digests[i], digests[j])
        }
    }

    private val usageYaml =
        """
        schemas:
          - name: usage
            version: 1
            fields:
              - {name: host, type: string}
              - {name: level, type: string}
        parser:
          format: json
          fields: {host: /host, region: /region, note: /note, tags: /tags/-}
        mapper:
          schema: {name: usage, version: 1}
          rules:
            - target: level
              constant: high
              when:
                all:
                  - {field: region, in: [east, west]}
                  - any:
                      - {field: note, via: [{extract: {pattern: 'cpu ([0-9.]+)%'}}], gt: 90}
                      - {field: tags, exists: true}
            - {target: level, constant: normal}
        resp:
          schema: {name: usage, version: 1}
        """.trimIndent() + "\n"

    private fun usage(
        from: String,
        to: String,
    ): String {
        assertTrue(from in usageYaml, from)
        return usageYaml.replaceFirst(from, to)
    }

    @Test
    fun nestedConditionsAndOpsDecideTheRule() {
        val specs = buildYaml(usageYaml, Registry())
        assertTrue(specs.report.diagnostics.isEmpty())
        for ((region, note, level) in listOf(
            Triple("east", "cpu 93.5% on web-01", "high"),
            Triple("east", "cpu 90% on web-01", "normal"),
            Triple("east", "idle", "normal"),
            Triple("north", "cpu 99%", "normal"),
        )) {
            val record =
                FieldRecord().apply {
                    insert("region", region)
                    insert("note", note)
                }
            assertEquals(Value.Str(level), specs.mapper!!.map(record).get("level"), "$region $note")
        }
    }

    @Test
    fun locatesErrorsInsideNestedConditions() {
        for ((from, to, path) in listOf(
            Triple("[east, west]", "[]", "all[0].in"),
            Triple("([0-9.]+)%", "[0-9]+%", "all[1].any[0].via[0].extract.pattern"),
            Triple("- {field: tags, exists: true}", "- {field: region, matches: '('}", "all[1].any[1].matches"),
            Triple("- {field: tags, exists: true}", "- all: []", "all[1].any[1].all"),
            Triple("{extract: {pattern: 'cpu ([0-9.]+)%'}}", "{split: {separator: ' '}}", "all[1].any[0].via[0].split"),
        )) {
            assertEquals("mapper.rules[0].when.$path", placed(buildError(usage(from, to), Registry())).second, to)
        }
        for ((text, kind, path) in listOf(
            Triple(usage("{field: region, in", "{field: area, in"), DiagnosticKind.UnknownSourceField("area"), "all[0].field"),
            Triple(
                usage("{field: tags, exists: true}", "{field: tags, equals: x}"),
                DiagnosticKind.ListSourceInCondition("level", "tags"),
                "all[1].any[1].field",
            ),
        )) {
            val found = Config.fromYaml(text).check().diagnostics.first { it.severity == Severity.ERROR }
            assertEquals(kind to "mapper.rules[0].when.$path", found.kind to found.path)
        }
        val year = usage("{extract: {pattern: 'cpu ([0-9.]+)%'}}", "{timestamp: {formats: ['[day].[month].[year repr:last_two]']}}")
        assertEquals(
            listOf("mapper.rules[0].when.all[1].any[0].via[0].timestamp.formats[0]"),
            Config.fromYaml(year).check().diagnostics.map { it.path },
        )
    }

    @Test
    fun tracesNestedConditionsWithTheirOps() {
        val origin = { path: String -> listOf(LineagePath("json", path)) }
        assertEquals(
            LineageCondition.All(
                listOf(
                    LineageCondition.Test("region", emptyList(), TestEntry.In(listOf("east", "west")), null, origin("/region")),
                    LineageCondition.Any(
                        listOf(
                            LineageCondition.Test("note", listOf("extract"), TestEntry.Compare(Comparison.GREATER, "90"), null, origin("/note")),
                            LineageCondition.Test("tags", emptyList(), TestEntry.Exists(true), null, origin("/tags/-")),
                        ),
                    ),
                ),
            ),
            buildYaml(usageYaml, Registry()).lineage!!.field("level")!!.condition,
        )
    }
}
