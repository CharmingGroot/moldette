package io.github.charminggroot.moldette.config

import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertIs
import kotlin.test.assertTrue

class CheckTest {
    private data class Located(
        val kind: DiagnosticKind,
        val severity: Severity,
        val path: String,
        val position: Pair<Int, Int>?,
    )

    private fun diagnostics(report: Report): List<Located> =
        report.diagnostics.map { Located(it.kind, it.severity, it.path, it.position?.let { p -> p.line to p.column }) }

    private fun checkYaml(text: String): Report = Config.fromYaml(text).check()

    private val empty = Report(emptyList())

    @Test
    fun accessLogFixturesReportOnlyTheDeprecatedFieldTheyMap() {
        for ((config, position) in listOf(
            Config.fromYaml(fixture("nginx_access.yaml")) to (14 to 9),
            Config.fromJson(fixture("nginx_access.json")) to null,
        )) {
            val expected =
                listOf(Located(DiagnosticKind.DeprecatedField("referer"), Severity.WARNING, "schemas[0].fields[9]", position))
            assertEquals(expected, diagnostics(config.check()))
            assertEquals(expected, diagnostics(config.build(Registry()).report))
        }
    }

    @Test
    fun reportsDeprecatedFieldsARuleOrTheParserStillFills() {
        val deprecated = { name: String, path: String, position: Pair<Int, Int> ->
            Located(DiagnosticKind.DeprecatedField(name), Severity.WARNING, path, position)
        }
        val note = deprecated("note", "schemas[0].fields[2]", 7 to 9)
        val channel = deprecated("channel", "mapper.rules[1].target", 19 to 16)
        val specs = buildYaml(DEPRECATED_FIELDS, Registry())
        assertEquals(listOf(note, channel), diagnostics(specs.report))
        assertEquals(
            "mapper.rules[1].target: deprecated field `channel` is mapped at line 19, column 16",
            specs.report.diagnostics[1].message,
        )
        val explicit = DEPRECATED_FIELDS.replace("  rules:\n", "  explicit_rules: true\n  rules:\n    - {target: id, from: id}\n")
        assertEquals(
            listOf(
                Located(DiagnosticKind.UnreadField("note"), Severity.WARNING, "parser.fields.note", 14 to 26),
                deprecated("channel", "mapper.rules[2].target", 21 to 16),
            ),
            diagnostics(checkYaml(explicit)),
        )

        val withoutParser =
            DEPRECATED_FIELDS.replace(
                "parser:\n  format: kv\n  pair_delimiter: \" \"\n  key_value_delimiter: \"=\"\n  fields: {id: id, note: note, total: total}\n",
                "",
            )
        assertEquals(listOf(deprecated("channel", "mapper.rules[1].target", 14 to 16)), diagnostics(checkYaml(withoutParser)))

        val unfilled = DEPRECATED_FIELDS.replace("note: note, ", "").replace("    - {target: channel, constant: web}\n", "")
        assertEquals(empty, checkYaml(unfilled))
    }

    @Test
    fun rejectsSourcesTheParserNeverOutputs() {
        val unknown = { name: String -> DiagnosticKind.UnknownSourceField(name) }
        assertEquals(
            listOf(
                Located(unknown("order_no"), Severity.ERROR, "mapper.rules[0].from", 15 to 26),
                Located(unknown("sum"), Severity.ERROR, "mapper.rules[1].coalesce[1]", 16 to 42),
                Located(unknown("amont"), Severity.ERROR, "mapper.rules[1].fallback", 16 to 58),
            ),
            diagnostics(checkYaml(UNKNOWN_SOURCES)),
        )

        val err = buildError(UNKNOWN_SOURCES, Registry())
        assertEquals(Triple(LoadErrorKind.Diagnostic(unknown("order_no")), "mapper.rules[0].from", 15 to 26), location(err))
        assertEquals("mapper.rules[0].from: the parser outputs no field `order_no` at line 15, column 26", err.message)

        val fixed =
            UNKNOWN_SOURCES
                .replace("from: order_no", "from: order_id")
                .replace(", sum]", "]")
                .replace("fallback: amont", "fallback: total")
        assertTrue(buildYaml(fixed, Registry()).report.diagnostics.isEmpty())
    }

    @Test
    fun reportsSchemaFieldsWithoutASource() {
        val absentId = Located(DiagnosticKind.AbsentRequiredField("id"), Severity.ERROR, "schemas[0].fields[0]", 5 to 9)
        val absentNote = Located(DiagnosticKind.AbsentField("note"), Severity.WARNING, "schemas[0].fields[1]", 6 to 9)
        val report = checkYaml(NO_RULES)
        assertTrue(report.hasErrors())
        assertEquals(listOf(absentId, absentNote), diagnostics(report))
        assertEquals(
            Triple(LoadErrorKind.Diagnostic(DiagnosticKind.AbsentRequiredField("id")), "schemas[0].fields[0]", 5 to 9),
            location(buildError(NO_RULES, Registry())),
        )

        val optional = NO_RULES.replace(", required: true", "")
        val specs = buildYaml(optional, Registry())
        assertTrue(!specs.report.hasErrors())
        assertEquals(
            listOf(Located(DiagnosticKind.AbsentField("id"), Severity.WARNING, "schemas[0].fields[0]", 5 to 9), absentNote),
            diagnostics(specs.report),
        )

        val explicit = "${NO_RULES}  explicit_rules: true\n  rules: [{target: amount, from: amount}]\n"
        assertEquals(listOf(absentId), diagnostics(checkYaml(explicit)))

        val declared = NO_RULES.replace("{amount: amount}", "{id: id, note: note, amount: amount}")
        assertEquals(empty, checkYaml(declared))
    }

    @Test
    fun reportsParserFieldsNoRuleReadsAcrossBodies() {
        val specs = buildYaml(fixture("order_bodies.yaml"), Registry())
        assertEquals(
            listOf(
                Located(DiagnosticKind.UnreadField("channel"), Severity.WARNING, "parser.fields.channel", 10 to 30),
                Located(DiagnosticKind.UnreadField("note"), Severity.WARNING, "parser.bodies[0].fields.note", 14 to 33),
            ),
            diagnostics(specs.report),
        )
    }

    @Test
    fun rejectsRespSchemasOtherThanTheMapperSchema() {
        val config = """schemas:
  - {name: order, version: 1, fields: [{name: id, type: string}]}
  - {name: order, version: 2, fields: [{name: id, type: string}]}
mapper:
  schema: {name: order, version: 1}
resp:
  schema: {name: order, version: 2}
"""
        val mismatch = { version: Long -> DiagnosticKind.SchemaMismatch("order", version) }
        val report = checkYaml(config)
        assertEquals(listOf(Located(mismatch(1), Severity.ERROR, "resp.schema", 7 to 11)), diagnostics(report))
        val message = "resp.schema: the mapper maps to schema `order` version 1 at line 7, column 11"
        assertEquals(message, report.diagnostics[0].message)
        assertEquals(message, buildError(config, Registry()).message)

        val json =
            Config.fromJson(
                """{"schemas": [{"name": "order", "version": 1, "fields": []}, {"name": "order", "version": 2, "fields": []}],
           "mapper": {"schema": {"name": "order", "version": 2}},
           "resp": {"schema": {"name": "order", "version": 1}}}""",
            )
        assertEquals(listOf(Located(mismatch(2), Severity.ERROR, "resp.schema", null)), diagnostics(json.check()))

        val same = config.replace("{name: order, version: 2}", "{name: order, version: 1}")
        assertEquals(empty, checkYaml(same))
    }

    @Test
    fun checksOnlyTheSectionsPresent() {
        val withoutParser =
            "${ORDER_SCHEMA}mapper:\n  schema: {name: order, version: 1}\n  rules:\n    - {target: id, from: order_no, fallback: number}\n"
        assertEquals(empty, checkYaml(withoutParser))

        val withoutMapper = "${ORDER_SCHEMA}parser: {format: json, fields: {id: /id, total: /total}}\nresp: {schema: {name: order, version: 1}}\n"
        assertEquals(empty, checkYaml(withoutMapper))

        val explicitWithoutParser = """schemas:
  - {name: order, version: 1, fields: [{name: id, type: string, required: true}]}
mapper: {schema: {name: order, version: 1}, explicit_rules: true}
"""
        assertEquals(
            listOf(Located(DiagnosticKind.AbsentRequiredField("id"), Severity.ERROR, "schemas[0].fields[0]", 2 to 40)),
            diagnostics(checkYaml(explicitWithoutParser)),
        )

        val undefinedSchema = UNKNOWN_SOURCES.replace("schema: {name: order, version: 1}", "schema: {name: order, version: 3}")
        assertEquals(empty, checkYaml(undefinedSchema))
        assertIs<LoadErrorKind.UnknownSchema>(buildError(undefinedSchema, Registry()).kind)
    }

    @Test
    fun checksCallerDefinedParsersByTheirDeclaredFields() {
        assertEquals(empty, checkYaml(FIXED_ORDERS))

        val renamed = FIXED_ORDERS.replace("from: status", "from: state")
        assertEquals(
            listOf(
                Located(DiagnosticKind.UnreadField("status"), Severity.WARNING, "parser.fields.status", 13 to 35),
                Located(DiagnosticKind.UnknownSourceField("state"), Severity.ERROR, "mapper.rules[1].from", 22 to 13),
            ),
            diagnostics(checkYaml(renamed)),
        )
    }

    @Test
    fun rejectsReferencesToUndefinedSchemas() {
        val err =
            buildError("schemas:\n  - {name: order, version: 1, fields: []}\nresp:\n  schema: {name: order, version: 2}\n", Registry())
        assertEquals(Triple(LoadErrorKind.UnknownSchema("order", 2), "resp.schema", 4 to 11), location(err))
        assertEquals("resp.schema: schema `order` version 2 is not defined at line 4, column 11", err.message)

        val json =
            kotlin.test.assertFailsWith<LoadException> {
                Config.fromJson("""{"mapper": {"schema": {"name": "order", "version": 1}}}""").build(Registry())
            }
        assertEquals(Triple(LoadErrorKind.UnknownSchema("order", 1), "mapper.schema", null), location(json))
    }

    @Test
    fun rejectsSchemasDefinedTwice() {
        val err =
            buildError(
                "schemas:\n  - {name: order, version: 1, fields: []}\n  - {name: order, version: 1, fields: []}\n",
                Registry(),
            )
        assertEquals(Triple(LoadErrorKind.DuplicateSchema("order", 1), "schemas[1]", 3 to 5), location(err))
    }

    @Test
    fun rejectsListSourcesOfScalarFieldsAndTheirSplits() {
        val config = """schemas:
  - name: host
    version: 1
    fields:
      - {name: name, type: string}
      - {name: ports, type: int, list: true}
      - {name: tags, type: string, list: true}
      - {name: skus, type: string, list: true}
parser:
  format: json
  fields: {ports: /ports/-, tags: /tags/-, skus: /items/-/sku, first: /items/0/sku}
mapper:
  schema: {name: host, version: 1}
  rules:
    - {target: name, from: skus, fallback: first}
    - {target: tags, from: tags, via: [{split: {separator: ","}}]}
    - {target: skus, coalesce: [first, skus]}
"""
        assertEquals(
            listOf(
                Triple(DiagnosticKind.ListSourceOfScalarField("name", "skus"), Severity.ERROR, "mapper.rules[0].from"),
                Triple(DiagnosticKind.SplitOfListSource("tags", "tags"), Severity.ERROR, "mapper.rules[1].from"),
            ),
            diagnostics(checkYaml(config)).map { Triple(it.kind, it.severity, it.path) },
        )
        assertTrue(
            buildError(config, Registry()).message.orEmpty().contains(
                "field `name` is not a list but reads the list of parser field `skus`",
            ),
        )
    }

    @Test
    fun checksTheFieldsATemplateNames() {
        val config = """schemas:
  - name: host
    version: 1
    fields:
      - {name: name, type: string}
      - {name: label, type: string}
      - {name: tags, type: string, list: true}
parser:
  format: json
  fields: {host: /host, domain: /domain, tags: /tags/-}
mapper:
  schema: {name: host, version: 1}
  rules:
    - {target: name, template: "{host}.{domain}"}
    - {target: label, template: "{host}-{zone}"}
    - {target: tags, template: "{host}:{tags}", via: [{split: {separator: ","}}]}
"""
        assertEquals(
            listOf(
                Triple(DiagnosticKind.UnknownSourceField("zone"), "mapper.rules[1].template", 15 to 33),
                Triple(DiagnosticKind.ListSourceInTemplate("tags", "tags"), "mapper.rules[2].template", 16 to 32),
            ),
            diagnostics(checkYaml(config)).map { Triple(it.kind, it.path, it.position) },
        )
        val withoutZone = config.replace("    - {target: label, template: \"{host}-{zone}\"}\n", "")
        assertTrue(
            buildError(withoutZone, Registry()).message.orEmpty().contains(
                "the template of field `tags` names parser field `tags`, which gives a list",
            ),
        )
    }

    @Test
    fun warnsAboutTimestampFormatsThatCanReadTwoDigitsOfAYearAlone() {
        fun warning(
            format: String,
            path: String,
        ) = Located(DiagnosticKind.YearWithoutCentury(format), Severity.WARNING, path, null)
        val expected =
            listOf(
                warning("[day].[month].[year repr:last_two]", "mapper.rules[0].via[1].timestamp.formats[1]"),
                warning(
                    "[first [[year]-[month]-[day]] [[year repr:last_two]-[month]-[day]]]",
                    "mapper.rules[1].via[0].timestamp.formats[1]",
                ),
                warning(
                    "[year base:iso_week repr:last_two]-W[week_number]-[weekday repr:monday]",
                    "mapper.rules[2].via[0].timestamp.formats[1]",
                ),
            )
        assertEquals(expected, diagnostics(checkYaml(TWO_DIGIT_YEARS)))
        val specs = buildYaml(TWO_DIGIT_YEARS, Registry())
        assertEquals(expected, diagnostics(specs.report))
        assertEquals(
            "mapper.rules[0].via[1].timestamp.formats[1]: format `[day].[month].[year repr:last_two]` " +
                "can read the last two digits of a year without its century, which are not used as a year",
            specs.report.diagnostics[0].message,
        )

        val withoutMapperSchema = TWO_DIGIT_YEARS.replace("  - name: order\n", "  - name: orders\n")
        assertEquals(expected, diagnostics(checkYaml(withoutMapperSchema)))
        val invalid = TWO_DIGIT_YEARS.replace("[year repr:last_two]\"", "[year repr:last_two\"")
        assertEquals(expected.drop(1), diagnostics(checkYaml(invalid)))
    }

    @Test
    fun warnsAboutTimestampFormatsThatReadANameOfUtcAsLocalTime() {
        fun warning(
            format: String,
            path: String,
        ) = Located(DiagnosticKind.UtcNameWithoutOffset(format), Severity.WARNING, path, null)
        val expected =
            listOf(
                warning("[year]-[month]-[day]T[hour]:[minute]:[second]Z", "mapper.rules[0].via[0].timestamp.formats[1]"),
                warning(
                    "[year]-[month]-[day]T[hour]:[minute]:[second][first [[offset_hour sign:mandatory]] [ UTC]]",
                    "mapper.rules[0].via[0].timestamp.formats[2]",
                ),
            )
        val report = buildYaml(UTC_NAMES, Registry()).report
        assertEquals(expected, diagnostics(report))
        assertEquals(
            "mapper.rules[0].via[0].timestamp.formats[1]: format `[year]-[month]-[day]T[hour]:[minute]:[second]Z` " +
                "has `Z`, `UTC` or `GMT` as text, which is read in the `time_zone` or `offset` of the op",
            report.diagnostics[0].message,
        )

        fun with(argument: String) = diagnostics(checkYaml(UTC_NAMES.replace("time_zone: Asia/Seoul", argument)))
        assertEquals(expected, with("offset: \"+09:00\""))
        for (argument in listOf("year: 2026", "offset: \"+00:00\"", "time_zone: Etc/UTC")) {
            assertEquals(emptyList(), with(argument), argument)
        }
    }

    @Test
    fun warnsAboutClassificationRulesThatNeverApply() {
        fun repeated(
            path: String,
            earlier: String,
            position: Pair<Int, Int>,
        ) = Located(DiagnosticKind.RepeatedRule(earlier), Severity.WARNING, path, position)
        val classifier = "mapper.classifiers[0].rules"
        val op = "mapper.rules[0].via[1].classify.rules"
        val expected =
            listOf(
                repeated("$classifier[2]", "$classifier[0]", 18 to 11),
                repeated("$classifier[4]", "$classifier[3]", 20 to 11),
                repeated("$classifier[6]", "$classifier[5]", 22 to 11),
                Located(DiagnosticKind.RuleForEveryText("login|"), Severity.WARNING, "$classifier[8].pattern", 24 to 21),
                repeated("$op[2]", "$op[0]", 36 to 17),
            )
        assertEquals(expected, diagnostics(checkYaml(HIDDEN_RULES)))
        assertEquals(expected, diagnostics(buildYaml(HIDDEN_RULES, Registry()).report))
    }

    private companion object {
        const val HIDDEN_RULES = """schemas:
  - name: event
    version: 1
    fields:
      - {name: code, type: string}
      - {name: kind, type: string}
parser:
  format: json
  fields: {message: /m, service: /s}
mapper:
  schema: {name: event, version: 1}
  classifiers:
    - from: message
      fields: [code]
      rules:
        - {pattern: 'timeout', when: {field: service, equals: payment}, values: {code: A}}
        - {pattern: 'timeout', when: {field: service, equals: cart}, values: {code: B}}
        - {pattern: 'timeout', when: {field: service, equals: payment}, values: {code: C}}
        - {pattern: 'queue', values: {code: D}}
        - {pattern: 'queue', when: {field: service, equals: cart}, values: {code: E}}
        - {when: {field: service, exists: false}, values: {code: F}}
        - {when: {field: service, exists: false}, values: {code: G}}
        - {pattern: 'order|', when: {field: service, equals: order}, values: {code: H}}
        - {pattern: 'login|', values: {code: I}}
        - {pattern: 'disk', values: {code: J}}
        - {pattern: 'disk', values: {code: K}}
  rules:
    - target: kind
      from: message
      via:
        - trim
        - classify:
            rules:
              - {pattern: 'disk', value: disk}
              - {pattern: '(?i)disk', value: disk}
              - {pattern: 'disk', value: storage}
              - {pattern: '.*', value: other}
"""

        const val UTC_NAMES =
            """schemas:
  - {name: order, version: 1, fields: [{name: placed_at, type: timestamp}]}
parser: {format: json, fields: {placed: /placed}}
mapper:
  schema: {name: order, version: 1}
  rules:
    - target: placed_at
      from: placed
      via:
        - timestamp:
            formats:
              - "[year]-[month]-[day]T[hour]:[minute]:[second]"
              - "[year]-[month]-[day]T[hour]:[minute]:[second]Z"
              - "[year]-[month]-[day]T[hour]:[minute]:[second][first [[offset_hour sign:mandatory]] [ UTC]]"
            time_zone: Asia/Seoul
resp:
  schema: {name: order, version: 1}
"""

        const val TWO_DIGIT_YEARS = """schemas:
  - name: order
    version: 1
    fields:
      - {name: id, type: string, required: true}
      - {name: placed_at, type: timestamp}
      - {name: shipped_at, type: timestamp}
      - {name: week, type: timestamp}
parser:
  format: delimited
  delimiter: ";"
  fields: {id: "0", placed: "1", shipped: "2", week: "3"}
mapper:
  schema: {name: order, version: 1}
  rules:
    - target: placed_at
      from: placed
      via:
        - trim
        - timestamp:
            year: 1999
            formats:
              - "[day].[month].[year]"
              - "[day].[month].[year repr:last_two]"
    - target: shipped_at
      from: shipped
      via:
        - timestamp:
            formats:
              - "[day].[month].[year repr:century][year repr:last_two]"
              - "[first [[year]-[month]-[day]] [[year repr:last_two]-[month]-[day]]]"
    - target: week
      from: week
      via:
        - timestamp:
            formats:
              - "[year base:iso_week]-W[week_number]-[weekday repr:monday]"
              - "[year base:iso_week repr:last_two]-W[week_number]-[weekday repr:monday]"
resp:
  schema: {name: order, version: 1}
"""

        const val UNKNOWN_SOURCES = """schemas:
  - name: order
    version: 1
    fields:
      - {name: id, type: string, required: true}
      - {name: amount, type: float}
      - {name: status, type: string}
parser:
  format: delimited
  delimiter: ","
  fields: {order_id: "0", total: "1", state: "2"}
mapper:
  schema: {name: order, version: 1}
  rules:
    - {target: id, from: order_no, fallback: order_id}
    - {target: amount, coalesce: [total, sum], fallback: amont}
    - {target: status, from: state}
"""
    }
}
