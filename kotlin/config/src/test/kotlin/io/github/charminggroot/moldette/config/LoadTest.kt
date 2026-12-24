package io.github.charminggroot.moldette.config

import io.github.charminggroot.moldette.core.Type
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertIs
import kotlin.test.assertNotNull
import kotlin.test.assertTrue

class LoadTest {
    private fun pairs(vararg entries: Pair<String, String>): List<Pair<String, String>> = entries.toList()

    @Test
    fun readsYamlAndJsonIntoTheSameModel() {
        val yaml = Config.fromYaml(fixture("nginx_access.yaml"))
        val json = Config.fromJson(fixture("nginx_access.json"))
        assertEquals(yaml, json)

        val schema = yaml.schemas[0]
        assertEquals("access" to 1L, schema.name to schema.version)
        assertEquals(11, schema.fields.size)
        assertEquals(Type.IP, schema.fields[0].type)
        assertTrue(schema.fields[0].isRequired && !schema.fields[0].isDeprecated)
        assertTrue(schema.fields[9].isDeprecated)

        val parser = assertNotNull(yaml.parser)
        val format = assertIs<FormatEntry.Regex>(parser.format)
        assertTrue(format.pattern.startsWith("""^(?P<remote_addr>\S+) \S+"""))
        assertEquals(10, parser.fields.size)
        assertEquals("uri" to "uri", parser.fields[3])
        assertTrue(parser.isEmptyAsNone)

        val mapper = assertNotNull(yaml.mapper)
        assertEquals("access" to 1L, mapper.schema.name to mapper.schema.version)
        assertTrue(!mapper.isExplicitRules)
        val client = mapper.rules[0]
        assertEquals("client", client.target)
        assertEquals(SourceEntry.From("forwarded_for"), client.source)
        assertEquals("remote_addr", client.fallback)
        assertEquals(listOf(OpEntry.Split(','.code, 0), OpEntry.Trim), client.via)
        assertEquals(
            listOf(
                OpEntry.Timestamp(
                    listOf("[day]/[month repr:short]/[year]:[hour]:[minute]:[second] [offset_hour][offset_minute]"),
                    null,
                    null,
                    null,
                ),
            ),
            mapper.rules[1].via,
        )
        assertEquals(
            OpEntry.Lookup(
                pairs(
                    "1" to "informational",
                    "2" to "success",
                    "3" to "redirection",
                    "4" to "client_error",
                    "5" to "server_error",
                ),
                null,
                false,
            ),
            mapper.rules[4].via[1],
        )
        assertEquals(SourceEntry.Constant("web-01"), mapper.rules[6].source)

        val resp = assertNotNull(yaml.resp)
        assertEquals("access" to 1L, resp.schema.name to resp.schema.version)
        assertTrue(!resp.isStrict)
    }

    @Test
    fun keepsScalarTextAsWritten() {
        val config =
            Config.fromYaml(
                """
parser:
  format: delimited
  delimiter: ","
  fields: {id: 0, code: 01}
mapper:
  schema: {name: order, version: 1}
  rules:
    - target: code
      from: code
      via:
        - lookup: {table: {01: one, "02": two, 1.50: price, true: yes}}
    - target: tier
      constant: 007
""",
            )
        val parser = assertNotNull(config.parser)
        assertEquals(FormatEntry.Delimited(','.code), parser.format)
        assertEquals(pairs("id" to "0", "code" to "01"), parser.fields)
        val rules = assertNotNull(config.mapper).rules
        assertEquals(
            listOf(OpEntry.Lookup(pairs("01" to "one", "02" to "two", "1.50" to "price", "true" to "yes"), null, false)),
            rules[0].via,
        )
        assertEquals(SourceEntry.Constant("007"), rules[1].source)
    }

    @Test
    fun readsASubsetOfSections() {
        val parserOnly = Config.fromYaml("parser: {format: kv, pair_delimiter: ' ', key_value_delimiter: '='}")
        assertEquals(FormatEntry.Kv(' '.code, '='.code), parserOnly.parser?.format)
        assertTrue(parserOnly.schemas.isEmpty())
        assertTrue(parserOnly.mapper == null && parserOnly.resp == null)

        val respOnly =
            Config.fromJson(
                """{"schemas": [{"name": "order", "version": 2, "fields": []}],
            "resp": {"schema": {"name": "order", "version": 2}, "strict": true}}""",
            )
        assertTrue(respOnly.parser == null && respOnly.mapper == null)
        assertEquals(true, respOnly.resp?.isStrict)
    }

    @Test
    fun readsBodiesWithTheirPath() {
        val config =
            Config.fromYaml(
                """
parser:
  format: regex
  pattern: '^(?P<time>\S+) (?P<app>[^\[]+)\[(?P<pid>\d+)\]:(?: (?P<body>.*))?${'$'}'
  fields: {time: time, app: app}
  bodies:
    - path: body
      format: json
      fields: {order_id: /order_id, amount: /amount}
""",
            )
        val body = assertNotNull(config.parser).bodies[0]
        assertEquals("body", body.path)
        assertEquals(FormatEntry.Json, body.parser.format)
        assertEquals(pairs("order_id" to "/order_id", "amount" to "/amount"), body.parser.fields)
    }

    @Test
    fun keepsNamesAndArgumentsOfCallerDefinedOpsAndParsers() {
        val config =
            Config.fromYaml(
                """
parser:
  format: fixed_width
  widths: [4, 8]
  fields: {id: "0"}
mapper:
  schema: {name: order, version: 1}
  rules:
    - target: id
      from: id
      via:
        - mask
        - pad: {width: 8}
""",
            )
        val parser = assertNotNull(config.parser)
        val format = assertIs<FormatEntry.Custom>(parser.format)
        assertTrue(format.name == "fixed_width" && !format.arguments.isEmpty())
        assertEquals(pairs("id" to "0"), parser.fields)
        val via = assertNotNull(config.mapper).rules[0].via
        val mask = assertIs<OpEntry.Custom>(via[0])
        assertTrue(mask.name == "mask" && mask.arguments.isEmpty())
        val pad = assertIs<OpEntry.Custom>(via[1])
        assertTrue(pad.name == "pad" && !pad.arguments.isEmpty())
    }

    @Test
    fun rejectsUnknownKeyWithPathAndPosition() {
        val err = yamlError(UNKNOWN_ARGUMENT)
        assertEquals(Triple(LoadErrorKind.UnknownKey("indx"), "mapper.rules[0].via[0].split", 7 to 35), location(err))
        assertEquals("mapper.rules[0].via[0].split: unknown key `indx` at line 7, column 35", err.message)

        val json =
            jsonError(
                """{"mapper": {"schema": {"name": "order", "version": 1},
            "rules": [{"target": "id", "from": "id", "via": [{"split": {"separator": "-", "indx": 0}}]}]}}""",
            )
        assertEquals(Triple(LoadErrorKind.UnknownKey("indx"), "mapper.rules[0].via[0].split", null), location(json))
    }

    @Test
    fun rejectsKeysOfAnotherFormat() {
        val err = yamlError("parser:\n  format: json\n  delimiter: ','\n")
        assertEquals(Triple(LoadErrorKind.UnknownKey("delimiter"), "parser", 3 to 3), location(err))
    }

    @Test
    fun rejectsValueOfWrongKindAtItsPath() {
        val err = yamlError(UNKNOWN_ARGUMENT.replace("indx: 0", "index: first"))
        assertEquals(
            Triple(LoadErrorKind.TypeMismatch(ValueKind.INTEGER), "mapper.rules[0].via[0].split.index", 7 to 42),
            location(err),
        )

        val type = yamlError("schemas:\n  - {name: order, version: 1, fields: [{name: id, type: decimal}]}\n")
        assertEquals(Triple(LoadErrorKind.UnknownFieldType("decimal"), "schemas[0].fields[0].type", 2 to 57), location(type))

        val valueEnd = yamlError("parser: {format: kv, pair_delimiter: ' ', key_value_delimiter: '=', value_end: line}\n")
        assertEquals(Triple(LoadErrorKind.UnknownValueEnd("line"), "parser.value_end", 1 to 80), location(valueEnd))

        for (version in listOf("\"1\"", "1.0", "-1")) {
            val json = jsonError("""{"resp": {"schema": {"name": "order", "version": $version}}}""")
            assertEquals(Triple(LoadErrorKind.TypeMismatch(ValueKind.INTEGER), "resp.schema.version", null), location(json))
        }

        val range = yamlError("resp: {schema: {name: order, version: 4294967296}}")
        assertEquals(LoadErrorKind.IntegerOutOfRange("4294967296"), range.kind)
    }

    @Test
    fun rejectsDuplicateKeys() {
        val err = yamlError("parser:\n  format: json\n  format: kv\n")
        assertEquals(Triple(LoadErrorKind.DuplicateKey("format"), "parser", 3 to 3), location(err))

        val json = jsonError("""{"parser": {"format": "json", "fields": {"id": "/id", "id": "/key"}}}""")
        assertEquals(Triple(LoadErrorKind.DuplicateKey("id"), "parser.fields", null), location(json))
    }

    @Test
    fun rejectsConflictingOrMissingRuleSource() {
        val err = yamlError("mapper:\n  schema: {name: order, version: 1}\n  rules:\n    - {target: id, from: id, constant: x}\n")
        assertEquals(Triple(LoadErrorKind.ConflictingKeys("from", "constant"), "mapper.rules[0]", 4 to 30), location(err))

        val missing = yamlError("mapper:\n  schema: {name: order, version: 1}\n  rules:\n    - {target: id}\n")
        assertEquals(
            Triple(LoadErrorKind.MissingOneOf(listOf("from", "coalesce", "constant", "template", "candidates")), "mapper.rules[0]", 4 to 7),
            location(missing),
        )
    }

    @Test
    fun rejectsLookupDefaultTogetherWithKeepUnmatched() {
        val err =
            yamlError(
                "mapper:\n  schema: {name: order, version: 1}\n  rules:\n    - target: id\n      from: id\n      via:\n" +
                    "        - lookup: {table: {a: b}, default: x, keep_unmatched: true}\n",
            )
        assertEquals(
            Triple(LoadErrorKind.ConflictingKeys("default", "keep_unmatched"), "mapper.rules[0].via[0].lookup", 7 to 47),
            location(err),
        )
    }

    @Test
    fun rejectsUnknownOrMissingKeysOfAClassifyRule() {
        val config = { rule: String ->
            "mapper:\n  schema: {name: order, version: 1}\n  rules:\n    - target: id\n      from: id\n      via:\n" +
                "        - classify: {rules: [$rule]}\n"
        }
        val err = yamlError(config("{pattern: a, value: b, valu: c}"))
        assertEquals(
            Triple(LoadErrorKind.UnknownKey("valu"), "mapper.rules[0].via[0].classify.rules[0]", 7 to 53),
            location(err),
        )
        val missing = yamlError(config("{pattern: a}"))
        assertEquals("mapper.rules[0].via[0].classify.rules[0]", missing.path, missing.message)
    }

    @Test
    fun rejectsMoreThanOneOpNameInAViaItem() {
        val err =
            yamlError(
                "mapper:\n  schema: {name: order, version: 1}\n  rules:\n    - target: id\n      from: id\n      via:\n" +
                    "        - split: {separator: '-', index: 0}\n          trim:\n",
            )
        assertEquals(Triple(LoadErrorKind.ConflictingKeys("split", "trim"), "mapper.rules[0].via[0]", 8 to 11), location(err))
    }

    @Test
    fun rejectsAnchorsAliasesAndTags() {
        val anchor = yamlError("schemas: &all []\n")
        assertEquals(Triple(LoadErrorKind.AnchorOrAlias, "schemas", 1 to 15), location(anchor))

        val alias = yamlError("parser: {format: json}\nresp: *missing\n")
        assertIs<LoadErrorKind.Syntax>(alias.kind)

        val tag = yamlError("resp:\n  schema: {name: order, version: !!int 1}\n")
        assertEquals(Triple(LoadErrorKind.Tag, "resp.schema.version", 2 to 40), location(tag))
    }

    @Test
    fun rejectsMoreThanOneDocument() {
        val err = yamlError("parser: {format: json}\n---\nresp: {}\n")
        assertEquals(Triple(LoadErrorKind.MultipleDocuments, "", 2 to 1), location(err))
    }

    @Test
    fun rejectsDeepNesting() {
        val text = "parser: " + "[".repeat(200) + "]".repeat(200)
        assertEquals(LoadErrorKind.NestingTooDeep, yamlError(text).kind)
    }

    @Test
    fun reportsSyntaxErrorsWithPosition() {
        val err = jsonError("{\"parser\": }")
        val kind = assertIs<LoadErrorKind.Syntax>(err.kind)
        assertTrue("line" !in kind.detail, kind.detail)
        assertEquals(1 to 12, err.position?.let { it.line to it.column })

        val yaml = yamlError("parser: {format: json\n")
        assertIs<LoadErrorKind.Syntax>(yaml.kind)
        assertNotNull(yaml.position)

        assertEquals(LoadErrorKind.TypeMismatch(ValueKind.MAP), yamlError("").kind)
    }

    @Test
    fun readsJsonNumbersAsRustFormatsThem() {
        val config =
            Config.fromJson(
                """{"parser": {"format": "x", "a": [0, -0, 1.0, 1e2, 1E-7, 0.0001, 1e15, 1e16, 18446744073709551616, 5e-324]}}""",
            )
        val format = assertIs<FormatEntry.Custom>(assertNotNull(config.parser).format)
        val numbers = (format.arguments.entries[0].node.value as NodeValue.Sequence).items.map { (it.value as NodeValue.Number).text }
        assertEquals(
            listOf("0", "-0.0", "1.0", "100.0", "1e-7", "0.0001", "1000000000000000.0", "1e16", "1.8446744073709552e19", "5e-324"),
            numbers,
        )
        assertIs<LoadErrorKind.Syntax>(jsonError("""{"parser": {"format": "x", "a": 1e400}}""").kind)
    }

    @Test
    fun copiesNothingTheCallerCanChange() {
        val keys = mutableListOf("a", "b")
        val kind = LoadErrorKind.MissingOneOf(keys)
        keys.add("c")
        assertEquals(listOf("a", "b"), kind.keys)
    }

    private companion object {
        const val UNKNOWN_ARGUMENT = """mapper:
  schema: {name: order, version: 1}
  rules:
    - target: id
      from: id
      via:
        - split: {separator: "-", indx: 0}
"""
    }
}
