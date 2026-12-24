package io.github.charminggroot.moldette.config

import io.github.charminggroot.moldette.core.Field
import io.github.charminggroot.moldette.core.FieldRecord
import io.github.charminggroot.moldette.core.OutputSchema
import io.github.charminggroot.moldette.core.SpecException
import io.github.charminggroot.moldette.core.Type
import io.github.charminggroot.moldette.core.Value
import io.github.charminggroot.moldette.mapper.MapperSpec
import io.github.charminggroot.moldette.mapper.Rule
import io.github.charminggroot.moldette.mapper.TimestampDefaults
import io.github.charminggroot.moldette.mapper.Unmatched
import io.github.charminggroot.moldette.parser.Format
import io.github.charminggroot.moldette.parser.ParseResult
import io.github.charminggroot.moldette.parser.ParserSpec
import io.github.charminggroot.moldette.parser.ValueEnd
import io.github.charminggroot.moldette.resp.RespSpec
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertIs
import kotlin.test.assertNotEquals
import kotlin.test.assertTrue

class LoweringTest {
    private fun accessSchema(): OutputSchema =
        listOf(
            Field("client", Type.IP).required(),
            Field("time", Type.TIMESTAMP).required(),
            Field("method", Type.STRING),
            Field("path", Type.STRING),
            Field("http_version", Type.STRING),
            Field("status", Type.INT).required(),
            Field("status_class", Type.STRING),
            Field("bytes", Type.INT),
            Field("user_agent", Type.STRING),
            Field("referer", Type.STRING).deprecated(),
            Field("site", Type.STRING),
        ).fold(OutputSchema.builder("access", 1)) { builder, field -> builder.field(field) }.build()

    private fun deprecatedSchema(): OutputSchema =
        OutputSchema
            .builder("order", 1)
            .field(Field("id", Type.STRING).required())
            .field(Field("coupon", Type.STRING).required().deprecated())
            .field(Field("note", Type.STRING).deprecated())
            .field(Field("channel", Type.STRING).deprecated())
            .field(Field("amount", Type.FLOAT))
            .build()

    private fun accessLogSpecs(): List<Specs> =
        listOf(Config.fromYaml(fixture("nginx_access.yaml")), Config.fromJson(fixture("nginx_access.json"))).map {
            it.build(Registry())
        }

    private fun mapperError(rules: String): LoadException =
        buildError("${ORDER_SCHEMA}mapper:\n  schema: {name: order, version: 1}\n  rules:\n$rules", Registry())

    @Test
    fun wrapsSpecErrorsWithKeyPath() {
        val err =
            buildError(
                "schemas:\n  - {name: order, version: 1, fields: [{name: id, type: string}, {name: id, type: int}]}\n",
                Registry(),
            )
        assertEquals(Triple(spec(SpecException.DuplicateField("id")), "schemas[0].fields[1].name", 2 to 73), location(err))
    }

    @Test
    fun locatesItemMarksInNamesAndInvalidItemLimits() {
        val cases =
            listOf(
                Triple(
                    "{name: id, type: string}, {name: 'tags[0]', type: string}",
                    SpecException.InvalidFieldName("tags[0]"),
                    "schemas[0].fields[1].name",
                ),
                Triple(
                    "{name: id, type: string}, {name: tags, type: string, list: true, max_items: 0}",
                    invalidArgument("max_items", "0"),
                    "schemas[0].fields[1].max_items",
                ),
                Triple("{name: id, type: string, max_items: 4}", invalidArgument("max_items", "4"), "schemas[0].fields[0].max_items"),
            )
        for ((fields, kind, path) in cases) {
            val err = buildError("schemas:\n  - {name: order, version: 1, fields: [$fields]}\n", Registry())
            assertEquals(spec(kind) to path, placed(err), fields)
        }
    }

    @Test
    fun keepsRequiredAndDeprecatedFlags() {
        assertEquals(listOf(deprecatedSchema()), buildYaml(DEPRECATED_FIELDS, Registry()).schemas)
    }

    @Test
    fun wrapsParserSpecErrorsWithKeyPath() {
        val cases =
            listOf(
                Triple(
                    "parser: {format: delimited, delimiter: ',', fields: {id: '0', amount: x}}",
                    SpecException.InvalidPath("x"),
                    "parser.fields.amount",
                ),
                Triple(
                    "parser: {format: regex, pattern: '(?P<id>', fields: {id: id}}",
                    invalidPattern("pattern", "(?P<id>"),
                    "parser.pattern",
                ),
                Triple("parser: {format: delimited, delimiter: '\"'}", invalidArgument("delimiter", "\""), "parser.delimiter"),
                Triple(
                    "parser: {format: delimited, delimiter: ',', bodies: [{path: body, format: json}]}",
                    SpecException.InvalidPath("body"),
                    "parser.bodies[0].path",
                ),
                Triple(
                    "parser: {format: delimited, delimiter: ',', bodies: [{path: '1', format: json, fields: {id: order_id}}]}",
                    SpecException.InvalidPath("order_id"),
                    "parser.bodies[0].fields.id",
                ),
                Triple(
                    "parser: {format: delimited, delimiter: ',', fields: {id: '0'}, bodies: [{path: '1', format: json, fields: {id: /id}}]}",
                    SpecException.DuplicateField("id"),
                    "parser.bodies[0].fields.id",
                ),
            )
        for ((text, kind, path) in cases) {
            assertEquals(spec(kind) to path, placed(buildError(text, Registry())), text)
        }
    }

    @Test
    fun buildsBodiesRecursively() {
        val specs =
            buildYaml(
                """
parser:
  format: regex
  pattern: '^(?P<time>\S+) (?P<app>[^\[]+)\[(?P<pid>\d+)\]:(?: (?P<body>.*))?${'$'}'
  fields: {time: time, app: app}
  bodies:
    - path: body
      format: json
      fields: {order_id: /order_id}
      bodies:
        - path: /items
          format: delimited
          delimiter: ";"
          fields: {first_item: "0"}
""",
                Registry(),
            )
        val items = ParserSpec.builder(Format.Delimited(';')).field("first_item", "0").build()
        val order =
            ParserSpec
                .builder(Format.Json)
                .field("order_id", "/order_id")
                .body("/items", items)
                .build()
        val expected =
            ParserSpec
                .builder(Format.Regex("""^(?P<time>\S+) (?P<app>[^\[]+)\[(?P<pid>\d+)\]:(?: (?P<body>.*))?${'$'}"""))
                .field("time", "time")
                .field("app", "app")
                .body("body", order)
                .build()
        assertEquals(expected, specs.parser)
    }

    @Test
    fun buildsAParserOnlySection() {
        val specs = buildYaml("parser: {format: kv, pair_delimiter: ' ', key_value_delimiter: '=', fields: {id: id}}", Registry())
        assertEquals(ParserSpec.builder(Format.Kv(' ', '=')).field("id", "id").build(), specs.parser)
        assertTrue(specs.schemas.isEmpty())
        assertTrue(specs.mapper == null && specs.resp == null)
    }

    @Test
    fun buildsASectionWhoseValuesEndAtTheNextKey() {
        fun build(valueEnd: String) =
            buildYaml("parser: {format: kv, pair_delimiter: ' ', key_value_delimiter: '='$valueEnd, fields: {id: id}}", Registry()).parser

        fun expected(valueEnd: ValueEnd) = ParserSpec.builder(Format.Kv(' ', '=')).field("id", "id").valueEnd(valueEnd).build()
        assertEquals(expected(ValueEnd.NEXT_KEY), build(", value_end: next_key"))
        assertEquals(expected(ValueEnd.PAIR_DELIMITER), build(", value_end: pair_delimiter"))
        assertEquals(build(""), build(", value_end: pair_delimiter"))
        assertNotEquals(build(""), build(", value_end: next_key"))
    }

    @Test
    fun buildsNoneValuesOfASectionAndItsBodies() {
        val specs =
            buildYaml(
                """
parser:
  format: kv
  pair_delimiter: " "
  key_value_delimiter: "="
  fields: {id: id}
  none_values: ["-", "n/a"]
  ignored: [level]
  bodies:
    - {path: detail, format: json, fields: {sku: /sku}, none_values: [""], ignored: [/qty]}
""",
                Registry(),
            )
        val body =
            ParserSpec
                .builder(Format.Json)
                .field("sku", "/sku")
                .noneValues(listOf(""))
                .ignored(listOf("/qty"))
                .build()
        val expected =
            ParserSpec
                .builder(Format.Kv(' ', '='))
                .field("id", "id")
                .body("detail", body)
                .noneValues(listOf("-", "n/a"))
                .ignored(listOf("level"))
                .build()
        assertEquals(expected, specs.parser)
    }

    @Test
    fun buildsTheAccessLogParserSpec() {
        val pattern =
            """^(?P<remote_addr>\S+) \S+ \S+ \[(?P<time_local>[^\]]+)\] "(?P<method>\S+) (?P<uri>\S+) (?P<protocol>[^"]+)" """ +
                """(?P<status>\d{3}) (?P<bytes>\d+|-) "(?P<referer>[^"]*)" "(?P<agent>[^"]*)" "(?P<forwarded_for>[^"]*)"${'$'}"""
        val builder = ParserSpec.builder(Format.Regex(pattern))
        for (name in listOf(
            "remote_addr",
            "time_local",
            "method",
            "uri",
            "protocol",
            "status",
            "bytes",
            "referer",
            "agent",
            "forwarded_for",
        )) {
            builder.field(name, name)
        }
        val expected = builder.emptyAsNone().build()
        for (specs in accessLogSpecs()) assertEquals(expected, specs.parser)
    }

    @Test
    fun buildsCallerDefinedFormats() {
        val parsed = buildYaml(FIXED_ORDERS, registry()).parser!!.parse("A-1...paid....12.50...")
        val record = assertIs<ParseResult.Ok>(parsed).record
        assertEquals(listOf("order_id" to "A-1", "status" to "paid", "amount" to "12.50"), record.fields)
    }

    @Test
    fun wrapsSpecErrorsOfRulesWithKeyPath() {
        val err = mapperError("    - {target: id, from: id}\n    - {target: discount, from: discount}\n")
        assertEquals(Triple(spec(SpecException.UnknownField("discount")), "mapper.rules[1].target", 13 to 16), location(err))
        assertEquals("mapper.rules[1].target: field `discount` is not in the output schema at line 13, column 16", err.message)

        val cases =
            listOf(
                Triple(
                    "    - {target: id, from: id}\n    - {target: amount, from: total}\n    - {target: id, from: order_id}\n",
                    SpecException.DuplicateRule("id"),
                    "mapper.rules[2].target",
                ),
                Triple("    - {target: id, coalesce: []}\n", invalidArgument("coalesce.from", ""), "mapper.rules[0].coalesce"),
                Triple(
                    "    - target: id\n      from: id\n      via: [trim, {extract: {pattern: '^(\\d)'}}, {extract: {pattern: '('}}]\n",
                    invalidPattern("extract.pattern", "("),
                    "mapper.rules[0].via[2].extract.pattern",
                ),
                Triple(
                    "    - target: amount\n      from: total\n      via: [{extract: {pattern: '('}}]\n" +
                        "    - target: id\n      from: id\n      via: [{extract: {pattern: '('}}]\n",
                    invalidPattern("extract.pattern", "("),
                    "mapper.rules[1].via[0].extract.pattern",
                ),
                Triple(
                    "    - target: placed_at\n      from: time\n      via: [{timestamp: {formats: ['[year]-[month]-[day]', '[yaer]']}}]\n",
                    invalidArgument("timestamp.formats", "[yaer]"),
                    "mapper.rules[0].via[0].timestamp.formats[1]",
                ),
                Triple(
                    "    - target: placed_at\n      from: time\n      via: [{timestamp: {formats: []}}]\n",
                    invalidArgument("timestamp.formats", ""),
                    "mapper.rules[0].via[0].timestamp.formats",
                ),
                Triple(
                    "    - target: placed_at\n      from: time\n" +
                        "      via: [trim, {timestamp: {formats: ['[month repr:short] [day]'], year: 10000}}]\n",
                    invalidArgument("timestamp.year", "10000"),
                    "mapper.rules[0].via[1].timestamp.year",
                ),
                Triple(
                    "    - {target: id, from: id}\n    - {target: amount, from: total, default: none}\n",
                    invalidArgument("default", "none"),
                    "mapper.rules[1].default",
                ),
                Triple(
                    "    - target: placed_at\n      from: time\n" +
                        "      via: [{timestamp: {formats: ['[month repr:short] [day]'], offset: '09:00'}}]\n",
                    invalidArgument("timestamp.offset", "09:00"),
                    "mapper.rules[0].via[0].timestamp.offset",
                ),
                Triple(
                    "    - {target: id, template: '{id'}\n",
                    invalidArgument("template", "{id"),
                    "mapper.rules[0].template",
                ),
                Triple(
                    "    - target: id\n      from: id\n      via: [trim, {replace: {pattern: '(', with: x}}]\n",
                    invalidPattern("replace.pattern", "("),
                    "mapper.rules[0].via[1].replace.pattern",
                ),
                Triple(
                    "    - target: id\n      from: id\n      via: [{replace: {pattern: ',*', with: ''}}]\n",
                    invalidArgument("replace.pattern", ",*"),
                    "mapper.rules[0].via[0].replace.pattern",
                ),
                Triple(
                    "    - target: id\n      from: id\n      via: [trim, {replace: {pattern: '(\\d)', with: '$1'}}]\n",
                    invalidArgument("replace.with", "$1"),
                    "mapper.rules[0].via[1].replace.with",
                ),
                Triple(
                    "    - target: placed_at\n      from: time\n" +
                        "      via: [trim, {timestamp: {formats: ['[month repr:short] [day]'], time_zone: '+09:00'}}]\n",
                    invalidArgument("timestamp.time_zone", "+09:00"),
                    "mapper.rules[0].via[1].timestamp.time_zone",
                ),
                Triple(
                    "    - target: id\n      from: id\n" +
                        "      via: [trim, {classify: {rules: [{pattern: a, value: x}, {pattern: '(', value: y}]}}]\n",
                    invalidPattern("classify.pattern", "("),
                    "mapper.rules[0].via[1].classify.rules[1].pattern",
                ),
                Triple(
                    "    - target: id\n      from: id\n      via: [trim, {split: {separator: ','}}]\n",
                    invalidArgument("split.index", ""),
                    "mapper.rules[0].via[1].split",
                ),
                Triple(
                    "    - target: id\n      from: id\n      via: [{classify: {rules: []}}]\n",
                    invalidArgument("classify.rules", ""),
                    "mapper.rules[0].via[0].classify.rules",
                ),
            )
        for ((rules, kind, path) in cases) {
            assertEquals(spec(kind) to path, placed(mapperError(rules)), rules)
        }
    }

    @Test
    fun buildsTheAccessLogRules() {
        val expected =
            MapperSpec
                .builder(accessSchema())
                .rule(Rule("client", "forwarded_for").fallback("remote_addr").split(',', 0).trim())
                .rule(
                    Rule("time", "time_local").timestamp(
                        listOf("[day]/[month repr:short]/[year]:[hour]:[minute]:[second] [offset_hour][offset_minute]"),
                    ),
                ).rule(Rule("path", "uri").split('?', 0))
                .rule(Rule("http_version", "protocol").extract("""^HTTP/(\d(?:\.\d)?)${'$'}"""))
                .rule(
                    Rule("status_class", "status").extract("""^(\d)""").lookup(
                        listOf(
                            "1" to "informational",
                            "2" to "success",
                            "3" to "redirection",
                            "4" to "client_error",
                            "5" to "server_error",
                        ),
                    ),
                ).rule(Rule("user_agent", "agent"))
                .rule(Rule.constant("site", "web-01"))
                .build()
        for (specs in accessLogSpecs()) assertEquals(expected, specs.mapper)
    }

    @Test
    fun buildsAMapperSectionWithoutParserAndResp() {
        val specs =
            buildYaml(
                """
schemas:
  - {name: order, version: 1, fields: [{name: id, type: string}, {name: note, type: string}]}
mapper:
  schema: {name: order, version: 1}
  explicit_rules: true
  rules:
    - {target: id, from: order_id}
""",
                Registry(),
            )
        assertTrue(specs.parser == null && specs.resp == null)
        val schema =
            OutputSchema
                .builder("order", 1)
                .field(Field("id", Type.STRING))
                .field(Field("note", Type.STRING))
                .build()
        val explicit =
            MapperSpec
                .builder(schema)
                .explicitRules()
                .rule(Rule("id", "order_id"))
                .build()
        val sameName = MapperSpec.builder(schema).rule(Rule("id", "order_id")).build()
        assertEquals(explicit, specs.mapper)
        assertNotEquals(sameName, specs.mapper)
    }

    @Test
    fun buildsTimestampDefaults() {
        val specs =
            buildYaml(
                """
schemas:
  - {name: login, version: 1, fields: [{name: at, type: timestamp}]}
mapper:
  schema: {name: login, version: 1}
  rules:
    - target: at
      from: time
      via:
        - timestamp:
            formats: ["[month repr:short] [day padding:space] [hour]:[minute]:[second]"]
            year: 2023
            offset: "+09:00"
""",
                Registry(),
            )
        val schema = OutputSchema.builder("login", 1).field(Field("at", Type.TIMESTAMP)).build()
        val expected =
            MapperSpec
                .builder(schema)
                .rule(
                    Rule("at", "time").timestampWith(
                        listOf("[month repr:short] [day padding:space] [hour]:[minute]:[second]"),
                        TimestampDefaults().year(2023).offset("+09:00"),
                    ),
                ).build()
        assertEquals(expected, specs.mapper)
    }

    @Test
    fun buildsLookupValuesForTextsOutsideTheTable() {
        val specs =
            buildYaml(
                """
schemas:
  - {name: event, version: 1, fields: [{name: action, type: string}, {name: outcome, type: string}, {name: kind, type: string}]}
mapper:
  schema: {name: event, version: 1}
  rules:
    - {target: action, from: id, via: [{lookup: {table: {"1": create}, keep_unmatched: true}}]}
    - {target: outcome, from: error, via: [{lookup: {table: {}, default: failure}}]}
    - {target: kind, from: id, via: [{lookup: {table: {"1": create}, keep_unmatched: false}}]}
""",
                Registry(),
            )
        val schema =
            OutputSchema
                .builder("event", 1)
                .field(Field("action", Type.STRING))
                .field(Field("outcome", Type.STRING))
                .field(Field("kind", Type.STRING))
                .build()
        val expected =
            MapperSpec
                .builder(schema)
                .rule(Rule("action", "id").lookupWith(listOf("1" to "create"), Unmatched.Keep))
                .rule(Rule("outcome", "error").lookupWith(emptyList(), Unmatched.Value("failure")))
                .rule(Rule("kind", "id").lookup(listOf("1" to "create")))
                .build()
        assertEquals(expected, specs.mapper)
    }

    @Test
    fun buildsListFieldsAndRulesThatSplitIntoItems() {
        val specs =
            buildYaml(
                """
schemas:
  - name: host
    version: 1
    fields:
      - {name: addresses, type: ip, list: true}
      - {name: ports, type: int, list: true, max_items: 8}
mapper:
  schema: {name: host, version: 1}
  rules:
    - {target: addresses, from: ips, via: [{split: {separator: ","}}, trim]}
""",
                Registry(),
            )
        val schema =
            OutputSchema
                .builder("host", 1)
                .field(Field("addresses", Type.IP).list())
                .field(Field("ports", Type.INT).list().maxItems(8))
                .build()
        assertEquals(listOf(schema), specs.schemas)
        val expected = MapperSpec.builder(schema).rule(Rule("addresses", "ips").splitAll(',').trim()).build()
        assertEquals(expected, specs.mapper)
    }

    @Test
    fun buildsClassifyRulesAndTheirDefault() {
        val specs =
            buildYaml(
                """
schemas:
  - {name: event, version: 1, fields: [{name: kind, type: string}, {name: cleared, type: bool}]}
mapper:
  schema: {name: event, version: 1}
  rules:
    - target: kind
      from: message
      via: [{classify: {rules: [{pattern: 'timed out', value: timeout}, {pattern: failed, value: failure}]}}]
    - target: cleared
      from: message
      via: [{classify: {rules: [{pattern: 'changed state to up', value: "true"}], default: "false"}}]
""",
                Registry(),
            )
        val schema =
            OutputSchema
                .builder("event", 1)
                .field(Field("kind", Type.STRING))
                .field(Field("cleared", Type.BOOL))
                .build()
        val expected =
            MapperSpec
                .builder(schema)
                .rule(Rule("kind", "message").classify(listOf("timed out" to "timeout", "failed" to "failure")))
                .rule(Rule("cleared", "message").classifyWith(listOf("changed state to up" to "true"), "false"))
                .build()
        assertEquals(expected, specs.mapper)
    }

    @Test
    fun buildsRuleDefaults() {
        val specs =
            buildYaml(
                """
schemas:
  - {name: event, version: 1, fields: [{name: outcome, type: string}, {name: attempts, type: int}]}
mapper:
  schema: {name: event, version: 1}
  rules:
    - {target: outcome, from: error, via: [{lookup: {table: {}, default: failure}}], default: success}
    - {target: attempts, coalesce: [tries, retries], default: "0"}
""",
                Registry(),
            )
        val schema =
            OutputSchema
                .builder("event", 1)
                .field(Field("outcome", Type.STRING))
                .field(Field("attempts", Type.INT))
                .build()
        val expected =
            MapperSpec
                .builder(schema)
                .rule(Rule("outcome", "error").lookupWith(emptyList(), Unmatched.Value("failure")).default("success"))
                .rule(Rule.coalesce("attempts", listOf("tries", "retries")).default("0"))
                .build()
        assertEquals(expected, specs.mapper)
    }

    @Test
    fun buildsRulesOfDeprecatedFields() {
        val expected =
            MapperSpec
                .builder(deprecatedSchema())
                .rule(Rule("amount", "total"))
                .rule(Rule.constant("channel", "web"))
                .build()
        assertEquals(expected, buildYaml(DEPRECATED_FIELDS, Registry()).mapper)
    }

    @Test
    fun buildsCallerDefinedOps() {
        val record = FieldRecord()
        record.insert("order_id", "A-1")
        record.insert("status", "paid")
        record.insert("amount", "12.50")
        val mapped = buildYaml(FIXED_ORDERS, registry()).mapper!!.map(record)
        assertEquals(text("00000A-1"), mapped.get("order_id"))
        assertEquals(text("SETTLED"), mapped.get("status"))
        assertEquals(Value.Float(12.5), mapped.get("amount"))
    }

    @Test
    fun buildsARespSectionForTheReferencedVersion() {
        val specs =
            buildYaml(
                """
schemas:
  - {name: order, version: 1, fields: [{name: id, type: string, required: true}]}
  - {name: order, version: 2, fields: [{name: id, type: string}]}
resp: {schema: {name: order, version: 2}, strict: true}
""",
                Registry(),
            )
        assertEquals(2, specs.schemas.size)
        assertTrue(specs.parser == null && specs.mapper == null)
        val schema = OutputSchema.builder("order", 2).field(Field("id", Type.STRING)).build()
        assertEquals(RespSpec.builder(schema).strict().build(), specs.resp)
        assertNotEquals(RespSpec.builder(schema).build(), specs.resp)
    }

    @Test
    fun buildsTheAccessLogRespSpec() {
        val expected = RespSpec.builder(accessSchema()).build()
        for (specs in accessLogSpecs()) assertEquals(expected, specs.resp)
    }

    @Test
    fun buildsARespSectionWithDeprecatedFields() {
        assertEquals(RespSpec.builder(deprecatedSchema()).build(), buildYaml(DEPRECATED_FIELDS, Registry()).resp)
    }

    @Test
    fun rejectsMaxItemsAndIndexesBeyondAnInt() {
        val err = yamlError("schemas: [{name: o, version: 1, fields: [{name: a, type: int, list: true, max_items: 2147483648}]}]\n")
        assertEquals(LoadErrorKind.IntegerOutOfRange("2147483648"), err.kind)
    }
}
