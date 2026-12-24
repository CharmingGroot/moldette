package io.github.charminggroot.moldette.mapper

import io.github.charminggroot.moldette.core.Context
import io.github.charminggroot.moldette.core.EmptiedField
import io.github.charminggroot.moldette.core.ExplainField
import io.github.charminggroot.moldette.core.ExplainRead
import io.github.charminggroot.moldette.core.ExplainSource
import io.github.charminggroot.moldette.core.ExplainStep
import io.github.charminggroot.moldette.core.Field
import io.github.charminggroot.moldette.core.FieldRecord
import io.github.charminggroot.moldette.core.Mapped
import io.github.charminggroot.moldette.core.OutputSchema
import io.github.charminggroot.moldette.core.PatternErrorKind
import io.github.charminggroot.moldette.core.SpecException
import io.github.charminggroot.moldette.core.Type
import io.github.charminggroot.moldette.core.Value
import java.net.InetAddress
import java.util.concurrent.Callable
import java.util.concurrent.Executors
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFailsWith
import kotlin.test.assertNotEquals
import kotlin.test.assertNull
import kotlin.test.assertTrue

class MapperSpecTest {
    private class StripPrefix(
        private val prefix: Char,
    ) : Op {
        override val name: String get() = "strip_prefix"

        override fun apply(text: String): String = text.removePrefix(prefix.toString())
    }

    private object Reject : Op {
        override val name: String get() = "reject"

        override fun apply(text: String): String? = null
    }

    private object Cents : Op {
        override val name: String get() = "cents"

        override fun apply(text: String): String? {
            if (text.isEmpty() || !text.all { it in '0'..'9' }) return null
            val cents = text.toULongOrNull() ?: return null
            return "${cents / 100u}.${(cents % 100u).toString().padStart(2, '0')}"
        }
    }

    private object ThrowsOnEmpty : Op {
        override val name: String get() = "throws_on_empty"

        override fun apply(text: String): String {
            check(text.isNotEmpty()) { "empty order id" }
            return text
        }
    }

    private fun orderSchema(): OutputSchema =
        OutputSchema
            .builder("order", 1)
            .field(Field("order_id", Type.STRING).required())
            .field(Field("quantity", Type.INT))
            .field(Field("amount", Type.FLOAT))
            .field(Field("paid", Type.BOOL))
            .field(Field("ordered_at", Type.TIMESTAMP))
            .build()

    private fun orderSpec(): MapperSpec =
        MapperSpec
            .builder(orderSchema())
            .rule(Rule("order_id", "id").fallback("order_no"))
            .rule(Rule("quantity", "qty").trim().fallback("count"))
            .rule(Rule("amount", "total").via(StripPrefix('$')))
            .build()

    private fun mapWith(
        rule: Rule,
        vararg fields: Pair<String, String>,
    ): Mapped = MapperSpec.builder(orderSchema()).rule(rule).build().map(record(*fields))

    private fun record(vararg fields: Pair<String, String>): FieldRecord =
        FieldRecord().apply { for ((name, value) in fields) insert(name, value) }

    private fun str(text: String): Value = Value.Str(text)

    @Test
    fun opsRewriteTheRecordText() {
        val spec = MapperSpec.builder(orderSchema()).rule(Rule("order_id", "raw").trim().split('/', 1)).build()
        assertEquals(str("A-1"), spec.map(record("raw" to " shop/A-1 ")).get("order_id"))
        val custom = MapperSpec.builder(orderSchema()).rule(Rule("order_id", "raw").trim().via(StripPrefix('#'))).build()
        assertEquals(str("A-1"), custom.map(record("raw" to " #A-1 ")).get("order_id"))
    }

    private fun hostSpec(): MapperSpec {
        val schema =
            OutputSchema
                .builder("host", 1)
                .field(Field("addresses", Type.IP).list())
                .field(Field("ports", Type.INT).list().maxItems(3))
                .field(Field("tags", Type.STRING).list())
                .build()
        return MapperSpec
            .builder(schema)
            .rule(Rule("addresses", "ips").trim().splitAll(',').trim())
            .rule(Rule("ports", "ports").splitAll(','))
            .rule(Rule("tags", "tag").trim())
            .build()
    }

    private fun ip(text: String): Value = Value.Ip(IpAddress.parse(text) ?: error("valid address"))

    @Test
    fun listFieldsConvertEachItemAndReportTheItemsThatFail() {
        val spec = hostSpec()
        val mapped = spec.map(record("ips" to " 10.0.0.1, ::1,bad ", "ports" to "80,443,8080,9000", "tag" to " web "))
        assertEquals(Value.List(listOf(ip("10.0.0.1"), ip("::1"))), mapped.get("addresses"))
        assertNull(mapped.get("ports"))
        assertEquals(Value.List(listOf(str("web"))), mapped.get("tags"))
        assertEquals(listOf(EmptiedField("addresses[2]", "type"), EmptiedField("ports", "max_items")), mapped.emptied)

        val few = spec.map(record("ports" to "80,443"))
        assertEquals(Value.List(listOf(Value.Int(80), Value.Int(443))), few.get("ports"))
        assertTrue(few.emptied.isEmpty())
    }

    @Test
    fun explainRecordsAReadPerListItem() {
        val spec = hostSpec()
        val record = record("ips" to " 10.0.0.1,bad ")
        val (mapped, explain) = spec.explain(record)
        assertEquals(spec.map(record), mapped)
        val summary =
            explain.field("addresses")!!.reads.map { listOf(it.element, it.text, it.steps.size, it.value != null) }
        assertEquals(
            listOf(listOf(null, " 10.0.0.1,bad ", 1, false), listOf(0, "10.0.0.1", 1, true), listOf(1, "bad", 1, false)),
            summary,
        )
    }

    @Test
    fun listFieldsTakeRecordListsAsItems() {
        val schema =
            OutputSchema
                .builder("host", 1)
                .field(Field("ports", Type.INT).list().maxItems(3))
                .field(Field("tags", Type.STRING).list().required())
                .field(Field("name", Type.STRING))
                .build()
        val spec = MapperSpec.builder(schema).rule(Rule("ports", "ports").trim()).rule(Rule("name", "ports")).build()
        val record =
            FieldRecord().apply {
                insertList("ports", listOf(" 80", "x", "443"))
                insertList("tags", emptyList())
            }
        val mapped = spec.map(record)
        assertEquals(Value.List(listOf(Value.Int(80), Value.Int(443))), mapped.get("ports"))
        assertEquals(Value.List(emptyList()), mapped.get("tags"))
        assertNull(mapped.get("name"))
        assertEquals(listOf(EmptiedField("ports[1]", "type")), mapped.emptied)

        val reads = spec.explain(record).second.field("ports")!!.reads
        assertEquals(listOf(0 to " 80", 1 to "x", 2 to "443"), reads.map { it.element to it.text })
        assertTrue(reads.all { it.source == ExplainSource.Field("ports") })

        val over = FieldRecord().apply { insertList("ports", listOf("1", "2", "3", "4")) }
        val overMapped = spec.map(over)
        assertNull(overMapped.get("ports"))
        assertEquals(listOf(EmptiedField("ports", "max_items")), overMapped.emptied)
    }

    @Test
    fun listOpsAndDefaultsFitTheField() {
        val schema = OutputSchema.builder("host", 1).field(Field("name", Type.STRING)).field(Field("tags", Type.STRING).list()).build()
        val cases =
            listOf(
                Triple(Rule("name", "name").splitAll(','), "split.index", ""),
                Triple(Rule("tags", "tags").splitAll(',').splitAll(';'), "split.index", ""),
                Triple(Rule("tags", "tags").default("none"), "default", "none"),
            )
        for ((rule, name, value) in cases) {
            val err = assertFailsWith<SpecException.InvalidArgument> { MapperSpec.builder(schema).rule(rule).build() }
            assertEquals(name to value, err.name to err.value)
        }
    }

    @Test
    fun replaceSubstitutesEveryMatchWithItsGroups() {
        val cases =
            listOf(
                listOf(",", "", "1,234,567", "1234567"),
                listOf("(\\d+)-(\\d+)", "\${2}/\${1}", "10-20 and 3-4", "20/10 and 4/3"),
                listOf("(?P<user>\\w+)@(?P<host>\\w+)", "\${host}:\${user}", "me@here", "here:me"),
                listOf("(a)|(b)", "[\${1}\${2}]", "abc", "[a][b]c"),
                listOf("a", "\${0}\${0}", "banana", "baanaanaa"),
                listOf("x", "$$", "axb", "a\$b"),
                listOf("é", "e", "café", "cafe"),
                listOf("zz", "y", "abc", "abc"),
            )
        for ((pattern, with, text, expected) in cases) {
            assertEquals(str(expected), mapWith(Rule("order_id", "raw").replace(pattern, with), "raw" to text).get("order_id"), "$pattern $with $text")
        }
    }

    @Test
    fun classifyWritesTheValueOfTheFirstMatchingPattern() {
        val rules = listOf("timed out|timeout" to "timeout", "failed" to "failure", "time" to "time")
        val spec =
            MapperSpec
                .builder(orderSchema())
                .rule(Rule("order_id", "message").classify(rules))
                .rule(Rule("paid", "message").classifyWith(listOf("^payment (accepted|captured)" to "true"), "false"))
                .build()
        val cases =
            listOf(
                Triple("payment timed out after 3000 ms", "timeout", false),
                Triple("upload failed at the first time", "failure", false),
                Triple("payment captured", null, true),
            )
        for ((message, kind, paid) in cases) {
            val mapped = spec.map(record("message" to message))
            if (kind != null) {
                assertEquals(str(kind), mapped.get("order_id"), message)
            } else {
                assertEquals(listOf(EmptiedField("order_id", "classify")), mapped.emptied, message)
            }
            assertEquals(Value.Bool(paid), mapped.get("paid"), message)
        }
    }

    @Test
    fun lookupValuesAndConstants() {
        val spec =
            MapperSpec
                .builder(orderSchema())
                .rule(Rule("order_id", "channel").lookup(listOf("w" to "WEB", "s" to "STORE")))
                .rule(Rule.constant("quantity", "1"))
                .build()
        val mapped = spec.map(record("channel" to "s"))
        assertEquals(str("STORE"), mapped.get("order_id"))
        assertEquals(Value.Int(1), mapped.get("quantity"))
        val other =
            MapperSpec.builder(orderSchema()).rule(Rule("order_id", "channel").lookupWith(listOf("w" to "WEB"), Unmatched.Value("OTHER"))).build()
        assertEquals(str("OTHER"), other.map(record("channel" to "x")).get("order_id"))
        val constant = MapperSpec.builder(orderSchema()).rule(Rule.constant("order_id", "WEB")).build()
        assertEquals(str("WEB"), constant.map(FieldRecord()).get("order_id"))
    }

    @Test
    fun eachOpRewritesTextOrYieldsNoValue() {
        val cases =
            listOf(
                Triple(Rule("order_id", "raw").trim(), " A-1\t", "A-1"),
                Triple(Rule("order_id", "raw").split('/', 1), "shop/A-1/x", "A-1"),
                Triple(Rule("order_id", "raw").split('/', 3), "shop/A-1/x", null),
                Triple(Rule("order_id", "raw").extract("id=(\\w+)"), "?id=A1&x=2", "A1"),
                Triple(Rule("order_id", "raw").extract("id=(\\w+)"), "?x=2", null),
                Triple(Rule("order_id", "raw").extract("id=(\\d+)?"), "id=x", null),
                Triple(Rule("order_id", "raw").lookup(listOf("1" to "paid", "1" to "refunded")), "1", "paid"),
                Triple(Rule("order_id", "raw").lookup(listOf("1" to "paid")), "2", null),
                Triple(Rule("order_id", "raw").lookupWith(listOf("1" to "paid"), Unmatched.Value("other")), "2", "other"),
                Triple(Rule("order_id", "raw").lookupWith(listOf("1" to "paid"), Unmatched.Value("other")), "1", "paid"),
                Triple(Rule("order_id", "raw").lookupWith(listOf("1" to "paid"), Unmatched.Keep), "2", "2"),
                Triple(Rule("order_id", "raw").trim().lookupWith(listOf("1" to "paid"), Unmatched.Keep), " 4625 ", "4625"),
                Triple(Rule("order_id", "raw").lookupWith(listOf("1" to "paid"), Unmatched.Absent), "2", null),
                Triple(Rule("order_id", "raw").emptyAsNone(), "", null),
                Triple(Rule("order_id", "raw").emptyAsNone(), " ", " "),
                Triple(Rule("order_id", "raw").via(Cents), "1250", "12.50"),
                Triple(Rule("order_id", "raw").via(Cents), "12.50", null),
                Triple(Rule("order_id", "raw").via(Cents).split('.', 0), "1250", "12"),
                Triple(Rule("order_id", "raw").split(0x1F600, 1), "a😀b", "b"),
            )
        for ((rule, text, expected) in cases) {
            val mapped = mapWith(rule, "raw" to text)
            assertEquals(expected?.let(::str), mapped.get("order_id"), "$rule on $text")
            assertEquals(if (expected == null) 1 else 0, mapped.emptied.size, "$rule on $text")
        }
    }

    @Test
    fun opsRunInOrderBeforeConversion() {
        val trimmedFirst = mapWith(Rule("quantity", "qty").trim().split(' ', 0), "qty" to " 3 pcs")
        assertEquals(Value.Int(3), trimmedFirst.get("quantity"))
        val splitFirst = mapWith(Rule("quantity", "qty").split(' ', 0).trim(), "qty" to " 3 pcs")
        assertNull(splitFirst.get("quantity"))
        assertEquals(listOf(EmptiedField("quantity", "type")), splitFirst.emptied)
    }

    @Test
    fun rulesAreEqualOnlyWhenTheyShareCustomOps() {
        val rule = Rule("amount", "total").via(Cents)
        assertEquals(rule.fallback("x"), rule.fallback("x"))
        assertNotEquals(Rule("amount", "total").via(Cents), rule)
    }

    @Test
    fun customOpExceptionReachesTheCallerAndLeavesTheSpecUsable() {
        val spec = MapperSpec.builder(orderSchema()).rule(Rule("order_id", "id").via(ThrowsOnEmpty)).build()
        assertFailsWith<IllegalStateException> { spec.map(record("id" to "")) }
        assertEquals(str("A-1"), spec.map(record("id" to "A-1")).get("order_id"))
    }

    @Test
    fun templateWritesItsFieldsAndIsAbsentWhenOneIsMissing() {
        fun ts(seconds: Long) = Value.Timestamp(io.github.charminggroot.moldette.core.Timestamp.of(seconds, 0, 0)!!)
        val rule = { Rule.template("ordered_at", "{date}T{time}Z") }
        assertEquals(ts(1_794_994_200), mapWith(rule(), "date" to "2026-11-18", "time" to "09:30:00").get("ordered_at"))

        var mapped = mapWith(rule(), "date" to "2026-11-18")
        assertEquals(null, mapped.get("ordered_at"))
        assertTrue(mapped.emptied.isEmpty())

        mapped = mapWith(rule(), "date" to "2026-11-18", "time" to "")
        assertEquals(listOf(EmptiedField("ordered_at", "type")), mapped.emptied)

        mapped = mapWith(rule().fallback("at"), "date" to "2026-11-18", "at" to "2026-11-18T00:00:00Z")
        assertEquals(ts(1_794_960_000), mapped.get("ordered_at"))

        mapped = mapWith(Rule.template("order_id", "{{{region}-{number}}}").default("none"), "region" to "EU", "number" to "7")
        assertEquals(str("{EU-7}"), mapped.get("order_id"))
        mapped = mapWith(Rule.template("order_id", "{region}-{number}").default("none"), "region" to "EU")
        assertEquals(str("none"), mapped.get("order_id"))
    }

    @Test
    fun rejectsATemplateWithAnUnclosedOrLoneBrace() {
        for (template in listOf("{date", "{}", "date}", "{a{b}")) {
            val err =
                assertFailsWith<SpecException.InvalidArgument>(template) {
                    MapperSpec.builder(orderSchema()).rule(Rule.template("order_id", template)).build()
                }
            assertEquals("template" to template, err.name to err.value)
        }
    }

    @Test
    fun coalesceTakesTheFirstPresentSourceBeforeOps() {
        val rule = Rule.coalesce("quantity", listOf("qty", "count", "n")).trim()
        assertEquals(Value.Int(3), mapWith(rule, "n" to "4", "count" to " 3").get("quantity"))
        val unconvertible = mapWith(rule, "count" to "x", "n" to "4")
        assertNull(unconvertible.get("quantity"))
        assertEquals(listOf(EmptiedField("quantity", "type")), unconvertible.emptied)
        assertEquals(Value.Int(4), mapWith(rule.fallback("n"), "count" to "x", "n" to "4").get("quantity"))
        val missing = mapWith(Rule.coalesce("quantity", listOf("qty")))
        assertTrue(missing.values.isEmpty() && missing.emptied.isEmpty())
    }

    @Test
    fun absentOpResultFallsBackAndIsEmptiedWhenNothingRemains() {
        val rule = Rule("order_id", "id").emptyAsNone().fallback("order_no")
        val fallback = mapWith(rule, "id" to "", "order_no" to "B-2")
        assertEquals(str("B-2"), fallback.get("order_id"))
        assertTrue(fallback.emptied.isEmpty())
        val none = mapWith(rule, "id" to "", "order_no" to "")
        assertNull(none.get("order_id"))
        assertEquals(listOf(EmptiedField("order_id", "empty_as_none")), none.emptied)
    }

    @Test
    fun fallbackIsReadWhenThePrimarySourceYieldsNoValue() {
        val spec = orderSpec()
        val missing = spec.map(record("order_no" to "B-2", "count" to "3"))
        assertEquals(str("B-2"), missing.get("order_id"))
        assertEquals(Value.Int(3), missing.get("quantity"))
        val unconvertible = spec.map(record("qty" to "three", "count" to "3"))
        assertEquals(Value.Int(3), unconvertible.get("quantity"))
        assertTrue(unconvertible.emptied.isEmpty())
        assertEquals(str(""), spec.map(record("id" to "", "order_no" to "B-2")).get("order_id"))
        val both = spec.map(record("qty" to "three", "count" to "3.0"))
        assertNull(both.get("quantity"))
        assertEquals(listOf(EmptiedField("quantity", "type")), both.emptied)
    }

    private fun quantityCandidates(): Rule =
        Rule
            .candidates(
                "quantity",
                listOf(
                    Candidate("note").extract("qty=(\\S+)"),
                    Candidate("note").extract("(\\S+) pieces"),
                    Candidate.template("{tens}{ones}"),
                ),
            ).trim()

    @Test
    fun anEmptiedFieldNamesTheOpOrTheConversionWithoutAValue() {
        val day = { Rule("ordered_at", "raw").timestamp(listOf("[year]-[month]-[day]")) }
        val quantity = { Rule("quantity", "raw") }
        val cases =
            listOf(
                Triple(quantity().extract("a=(\\S+)"), "b=1", "extract"),
                Triple(quantity().extract("a=(\\S+)"), "a=x", "type"),
                Triple(quantity().trim().split(' ', 1), "1", "split"),
                Triple(quantity().lookup(listOf("a" to "1")), "b", "lookup"),
                Triple(quantity().via(Reject), "1", "reject"),
                Triple(Rule.template("quantity", "{raw} pieces"), "1", "type"),
                Triple(Rule("order_id", "raw").emptyAsNone(), "", "empty_as_none"),
                Triple(day(), "today", "timestamp"),
                Triple(day().trim(), "today", "timestamp"),
                Triple(Rule("ordered_at", "raw"), "today", "type"),
                Triple(quantity().fallback("raw").extract("(b)"), "a", "extract"),
            )
        for ((rule, text, by) in cases) {
            assertEquals(listOf(by), mapWith(rule, "raw" to text).emptied.map { it.by }, "$rule on $text")
        }
    }

    @Test
    fun aCandidateRejectedByAnOpOrTheConversionLeavesTheFieldToTheNext() {
        val cases =
            listOf(
                Triple(listOf("note" to "qty=3, or more"), null, "extract"),
                Triple(listOf("note" to "qty=3 or 4 pieces"), 3L, null),
                Triple(listOf("note" to "qty=three, 4 pieces"), 4L, null),
                Triple(listOf("note" to "none", "tens" to "1", "ones" to "2 "), 12L, null),
                Triple(listOf("note" to "none", "tens" to "1", "ones" to "x"), null, "type"),
                Triple(listOf("note" to "qty=three"), null, "extract"),
                Triple(listOf("tens" to "1", "ones" to "2"), 12L, null),
                Triple(listOf("note" to "none", "tens" to "1"), null, "extract"),
                Triple(listOf("tens" to "1"), null, null),
            )
        for ((fields, expected, by) in cases) {
            val mapped = mapWith(quantityCandidates(), *fields.toTypedArray())
            assertEquals(expected?.let(Value::Int), mapped.get("quantity"), "$fields")
            assertEquals(listOfNotNull(by?.let { EmptiedField("quantity", it) }), mapped.emptied, "$fields")
        }
    }

    @Test
    fun defaultAppliesWhenNoCandidateReadsAText() {
        val rule = quantityCandidates().default("1")
        assertEquals(Value.Int(1), mapWith(rule, "tens" to "1").get("quantity"))
        val rejected = mapWith(rule, "note" to "none")
        assertNull(rejected.get("quantity"))
        assertEquals(listOf(EmptiedField("quantity", "extract")), rejected.emptied)
        assertEquals(Value.Int(7), mapWith(rule.fallback("n"), "note" to "none", "n" to "7").get("quantity"))
    }

    @Test
    fun candidatesOfAListFieldSplitOnTheirOwnOrWithTheRule() {
        val schema = OutputSchema.builder("order", 1).field(Field("counts", Type.INT).list()).build()

        fun map(
            rule: Rule,
            vararg fields: Pair<String, String>,
        ): Pair<Value?, List<String>> {
            val mapped = MapperSpec.builder(schema).rule(rule).build().map(record(*fields))
            return mapped.get("counts") to mapped.emptied.map { it.name }
        }

        fun list(vararg items: Long): Value = Value.List(items.map(Value::Int))
        val own =
            Rule
                .candidates("counts", listOf(Candidate("a").extract("\\[(.*)\\]").splitAll(','), Candidate("b")))
                .trim()
        assertEquals(list(1, 2) to emptyList(), map(own, "a" to "[1, 2]"))
        assertEquals(list(1) to listOf("counts[1]"), map(own, "a" to "[1, x]"))
        assertEquals(list(5) to emptyList(), map(own, "a" to "1, 2", "b" to " 5 "))
        val shared =
            Rule
                .candidates("counts", listOf(Candidate("a").extract("\\[(.*)\\]"), Candidate("b")))
                .splitAll(',')
                .trim()
        assertEquals(list(5, 6) to emptyList(), map(shared, "a" to "1, 2", "b" to "5, 6"))

        val scalar = Rule.candidates("quantity", listOf(Candidate("a").splitAll(',')))
        for ((rule, target) in listOf(own.splitAll(';') to schema, scalar to orderSchema())) {
            val err = assertFailsWith<SpecException.InvalidArgument> { MapperSpec.builder(target).rule(rule).build() }
            assertEquals("split.index" to "", err.name to err.value)
        }
    }

    @Test
    fun rejectsARuleWithoutCandidatesAndAnInvalidCandidate() {
        fun build(vararg candidates: Candidate) =
            MapperSpec.builder(orderSchema()).rule(Rule.candidates("quantity", candidates.toList())).build()
        val empty = assertFailsWith<SpecException.InvalidArgument> { build() }
        assertEquals("candidates" to "", empty.name to empty.value)
        val template = assertFailsWith<SpecException.InvalidArgument> { build(Candidate("a"), Candidate.template("{a")) }
        assertEquals("template" to "{a", template.name to template.value)
        assertFailsWith<SpecException.InvalidPattern> { build(Candidate("a").extract("a")) }
    }

    @Test
    fun aRuleKeepsTheCandidatesItWasGiven() {
        val candidates = mutableListOf(Candidate("a"))
        val rule = Rule.candidates("quantity", candidates)
        candidates.clear()
        assertEquals(Value.Int(3), mapWith(rule, "a" to "3").get("quantity"))
    }

    @Test
    fun explainRecordsEachCandidateTriedInOrder() {
        val spec = MapperSpec.builder(orderSchema()).rule(quantityCandidates()).explicitRules().build()
        val record = record("note" to "qty=three 4 pieces")
        val events = Events()
        assertEquals(spec.map(record), spec.run(record, Context(), events, null))
        assertEquals(
            listOf(
                "read note qty=three 4 pieces",
                "step extract three",
                "step trim three",
                "coerced null",
                "read note qty=three 4 pieces",
                "step extract 4",
                "step trim 4",
            ),
            events.events.dropWhile { it != "field quantity" }.drop(1).take(7),
        )
    }

    @Test
    fun explicitRulesLeaveFieldsWithoutARuleAbsent() {
        val fields = arrayOf("order_id" to "A-1", "quantity" to "3", "paid" to "true")
        fun builder() = MapperSpec.builder(orderSchema()).rule(Rule("quantity", "quantity").trim())
        val implicit = builder().build().map(record(*fields))
        assertEquals(str("A-1"), implicit.get("order_id"))
        assertEquals(Value.Bool(true), implicit.get("paid"))

        val explicit = builder().explicitRules().build()
        val (mapped, explain) = explicit.explain(record(*fields))
        assertEquals(explicit.map(record(*fields)), mapped)
        assertEquals(listOf("quantity" to Value.Int(3)), mapped.values)
        assertTrue(mapped.emptied.isEmpty())
        assertEquals(
            listOf("order_id" to 0, "quantity" to 1, "amount" to 0, "paid" to 0, "ordered_at" to 0),
            explain.fields.map { it.name to it.reads.size },
        )
    }

    @Test
    fun rejectsInvalidOrEmptyOpArguments() {
        val cases =
            listOf(
                Triple(Rule.coalesce("quantity", emptyList()), "coalesce.from", ""),
                Triple(Rule("order_id", "raw").classify(emptyList()), "classify.rules", ""),
                Triple(Rule("order_id", "raw").split('/', -1), "split.index", "-1"),
                Triple(Rule("order_id", "raw").replace("a*", "x"), "replace.pattern", "a*"),
                Triple(Rule("order_id", "raw").replace("(?-u:\\b)", "x"), "replace.pattern", "(?-u:\\b)"),
                Triple(Rule("order_id", "raw").replace("(a)", "$1"), "replace.with", "$1"),
                Triple(Rule("order_id", "raw").replace("(a)", "\${2}"), "replace.with", "\${2}"),
                Triple(Rule("order_id", "raw").replace("(a)", "\${name}"), "replace.with", "\${name}"),
                Triple(Rule("order_id", "raw").replace("(a)", "\${1"), "replace.with", "\${1"),
                Triple(Rule("order_id", "raw").replace("(a)", "a$"), "replace.with", "a$"),
                Triple(Rule("order_id", "raw").replace("(a)", "\${}"), "replace.with", "\${}"),
            )
        for ((rule, name, value) in cases) {
            val err = assertFailsWith<SpecException.InvalidArgument> { MapperSpec.builder(orderSchema()).rule(rule).build() }
            assertEquals(name to value, err.name to err.value)
        }
        val patterns =
            listOf(
                Triple(Rule("order_id", "raw").extract("(A-"), "extract.pattern", PatternErrorKind.SYNTAX),
                Triple(Rule("order_id", "raw").extract("A++"), "extract.pattern", PatternErrorKind.NESTED_REPETITION),
                Triple(Rule("order_id", "raw").extract("A-1"), "extract.pattern", PatternErrorKind.CAPTURE_GROUPS),
                Triple(Rule("order_id", "raw").extract("(A|B)-(1)"), "extract.pattern", PatternErrorKind.CAPTURE_GROUPS),
                Triple(
                    Rule("order_id", "raw").classify(listOf("timeout" to "t", "(A-" to "a")),
                    "classify.pattern",
                    PatternErrorKind.SYNTAX,
                ),
                Triple(Rule("order_id", "raw").replace("(A-", ""), "replace.pattern", PatternErrorKind.SYNTAX),
            )
        for ((rule, name, kind) in patterns) {
            val err = assertFailsWith<SpecException.InvalidPattern> { MapperSpec.builder(orderSchema()).rule(rule).build() }
            assertEquals(name to kind, err.name to err.kind)
        }
    }

    @Test
    fun sharedSpecMapsAndExplainsTheSameFromSeveralThreads() {
        val spec = orderSpec()
        val records =
            (0..<64).map { i ->
                FieldRecord().apply {
                    insert("id", "A-$i")
                    insert("qty", if (i % 3 == 0) "x" else " $i ")
                    insert("total", "$$i.5")
                    insert("paid", if (i % 2 == 0) "true" else "false")
                }
            }
        val run = { records.map { spec.map(it) to spec.explain(it) } }
        val expected = run()
        for ((mapped, explained) in expected) assertEquals(mapped, explained.first)
        val pool = Executors.newFixedThreadPool(4)
        try {
            for (result in pool.invokeAll((0..<4).map { Callable(run) })) assertEquals(expected, result.get())
        } finally {
            pool.shutdown()
        }
    }

    @Test
    fun mapWithScratchGivesEachExtractItsOwnBuffer() {
        val spec =
            MapperSpec
                .builder(orderSchema())
                .rule(Rule("order_id", "raw").extract("id=(?P<id>[\\w-]+)"))
                .rule(Rule("quantity", "raw").extract("qty=(\\d+)"))
                .rule(Rule("amount", "total").trim().extract("\\$?([\\d.]+)"))
                .build()
        val scratch = spec.scratch()
        assertEquals(3, scratch.matchers.size)
        for (fields in listOf(
            listOf("raw" to "id=A-1 qty=3", "total" to " $9.5 "),
            listOf("raw" to "qty=7 id=B2"),
            listOf("raw" to "nothing", "total" to "free"),
        )) {
            val record = record(*fields.toTypedArray())
            assertEquals(spec.map(record), spec.mapWithScratch(record, Context(), scratch), fields.toString())
        }
    }

    private fun paymentSpec(): MapperSpec =
        MapperSpec
            .builder(orderSchema())
            .rule(Rule("order_id", "id"))
            .rule(Rule("amount", "refunded").`when`(Condition.equals("kind", "refund")))
            .rule(Rule("amount", "charged").`when`(Condition.oneOf("kind", listOf("charge", "capture"))))
            .rule(Rule.constant("amount", "0").`when`(Condition.matches("kind", "^void")))
            .rule(Rule("quantity", "qty").`when`(Condition.exists("sku")))
            .rule(Rule.constant("quantity", "1").`when`(Condition.absent("qty")))
            .rule(Rule("paid", "settled").`when`(Condition.equals("kind", "charge")))
            .rule(Rule.constant("paid", "false"))
            .build()

    @Test
    fun aFieldTakesTheFirstRuleWhoseConditionHolds() {
        data class Case(
            val fields: List<Pair<String, String>>,
            val amount: Double?,
            val quantity: Long?,
            val paid: Boolean,
        )
        val spec = paymentSpec()
        val cases =
            listOf(
                Case(listOf("kind" to "refund", "refunded" to "5.5", "charged" to "9"), 5.5, 1, false),
                Case(listOf("kind" to "capture", "charged" to "9", "qty" to "2"), 9.0, null, false),
                Case(listOf("kind" to "voided", "sku" to "S-1", "qty" to "3"), 0.0, 3, false),
                Case(listOf("kind" to "charge", "settled" to "true", "sku" to ""), null, null, true),
                Case(listOf("kind" to "Refund", "refunded" to "5.5"), null, 1, false),
                Case(listOf("refunded" to "5.5", "qty" to "4"), null, null, false),
            )
        for (case in cases) {
            val mapped = spec.map(record(*case.fields.toTypedArray()))
            assertEquals(case.amount?.let(Value::Float), mapped.get("amount"), case.fields.toString())
            assertEquals(case.quantity?.let(Value::Int), mapped.get("quantity"), case.fields.toString())
            assertEquals(Value.Bool(case.paid), mapped.get("paid"), case.fields.toString())
            assertTrue(mapped.emptied.isEmpty(), case.fields.toString())
        }
    }

    @Test
    fun aRuleThatAppliesEndsTheChoiceEvenWithoutAValue() {
        val spec = paymentSpec()
        val refund = spec.map(record("kind" to "refund", "refunded" to "x"))
        assertNull(refund.get("amount"))
        assertEquals(listOf(EmptiedField("amount", "type")), refund.emptied)

        val charge = spec.map(record("kind" to "charge", "charged" to "9"))
        assertEquals(Value.Float(9.0), charge.get("amount"))
        assertNull(charge.get("paid"))
        assertTrue(charge.emptied.isEmpty())
    }

    @Test
    fun conditionsTestListsOnlyForPresence() {
        val spec =
            MapperSpec
                .builder(orderSchema())
                .rule(Rule.constant("order_id", "listed").`when`(Condition.exists("tags")))
                .rule(Rule.constant("quantity", "1").`when`(Condition.absent("tags")))
                .rule(Rule.constant("amount", "1").`when`(Condition.matches("tags", "")))
                .build()
        val mapped = spec.map(FieldRecord().apply { insertList("tags", listOf("gift")) })
        assertEquals(str("listed"), mapped.get("order_id"))
        assertNull(mapped.get("quantity"))
        assertNull(mapped.get("amount"))
    }

    @Test
    fun conditionsAreCheckedWhenTheSpecIsBuilt() {
        fun build(vararg rules: Rule): MapperSpec = rules.fold(MapperSpec.builder(orderSchema())) { builder, rule -> builder.rule(rule) }.build()
        val repeated =
            assertFailsWith<SpecException.DuplicateRule> {
                build(
                    Rule("amount", "a").`when`(Condition.exists("a")),
                    Rule("amount", "b"),
                    Rule("amount", "c").`when`(Condition.exists("c")),
                )
            }
        assertEquals("amount", repeated.name)
        val empty = assertFailsWith<SpecException.InvalidArgument> { build(Rule("amount", "a").`when`(Condition.oneOf("kind", emptyList()))) }
        assertEquals("when.in" to "", empty.name to empty.value)
        val invalid = assertFailsWith<SpecException.InvalidPattern> { build(Rule("amount", "a").`when`(Condition.matches("kind", "("))) }
        assertEquals("when.matches" to "(", invalid.name to invalid.pattern)
        val lookAround =
            assertFailsWith<SpecException.InvalidPattern> { build(Rule("amount", "a").`when`(Condition.matches("kind", "(?=refund)"))) }
        assertEquals("when.matches", lookAround.name)
    }

    @Test
    fun aBacktrackingConditionHoldsWithinItsSteps() {
        val spec =
            MapperSpec
                .builder(orderSchema())
                .backtrackSteps(1_000)
                .rule(Rule.constant("order_id", "refund").`when`(Condition.matches("kind", "^(?!charge)(a+)+$")))
                .build()
        assertEquals(str("refund"), spec.map(record("kind" to "aaa")).get("order_id"))
        assertNull(spec.map(record("kind" to "a".repeat(40) + "b")).get("order_id"))
    }

    private fun applies(
        condition: Condition,
        vararg fields: Pair<String, String>,
    ): Boolean =
        MapperSpec
            .builder(orderSchema())
            .rule(Rule.constant("paid", "true").`when`(condition))
            .build()
            .map(record(*fields))
            .get("paid") != null

    @Test
    fun numbersCompareAsTheConditionSays() {
        val none = listOf(false, false, false, false)
        val more = listOf(true, true, false, false)
        val same = listOf(false, true, false, true)
        val less = listOf(false, false, true, true)
        for ((text, number, holds) in listOf(
            Triple("91", "90", more),
            Triple("90", "90", same),
            Triple("90.0", "90", same),
            Triple("9e1", "90", same),
            Triple("89.9", "90", less),
            Triple("-5", "-4.5", less),
            Triple("+007", "7", same),
            Triple("-0.0", "0", same),
            Triple("9007199254740993", "9007199254740992", more),
            Triple("9223372036854775808", "9223372036854775807", same),
            Triple("93%", "90", none),
            Triple(" 91", "90", none),
            Triple("1,024", "90", none),
            Triple("", "90", none),
            Triple("inf", "90", none),
            Triple("nan", "90", none),
            Triple("1e999", "90", none),
        )) {
            assertEquals(holds, Comparison.entries.map { applies(Condition.compare("load", it, number), "load" to text) }, "$text $number")
        }
        assertEquals(false, applies(Condition.compare("load", Comparison.LESS, "1")))
    }

    @Test
    fun allAndAnyCombineConditions() {
        val condition =
            Condition.all(
                listOf(
                    Condition.equals("kind", "charge"),
                    Condition.any(
                        listOf(
                            Condition.compare("total", Comparison.GREATER, "1000"),
                            Condition.oneOf("region", listOf("KR", "JP")),
                            Condition.absent("total"),
                        ),
                    ),
                ),
            )
        assertEquals(true, applies(condition, "kind" to "charge", "total" to "1000.5"))
        assertEquals(true, applies(condition, "kind" to "charge", "total" to "9", "region" to "JP"))
        assertEquals(false, applies(condition, "kind" to "charge", "total" to "9", "region" to "US"))
        assertEquals(true, applies(condition, "kind" to "charge"))
        assertEquals(false, applies(condition, "kind" to "refund", "total" to "5000"))
        assertEquals(false, applies(condition))
    }

    @Test
    fun conditionsTestTheTextAfterTheirOps() {
        val usage = Condition.compare("note", Comparison.GREATER, "90").withOps(Ops().extract("cpu ([0-9.]+)%"))
        assertEquals(true, applies(usage, "note" to "cpu 93.5% on web-01"))
        assertEquals(false, applies(usage, "note" to "cpu 12% on web-01"))
        assertEquals(false, applies(usage, "note" to "cpu 1.2.3%"))
        assertEquals(false, applies(usage, "note" to "memory 99%"))
        assertEquals(true, applies(Condition.equals("state", "paid").withOps(Ops().trim().lowercase()), "state" to " PAID "))
        assertEquals(true, applies(Condition.equals("ref", "A-1").withOps(Ops().via(StripPrefix('#'))), "ref" to "#A-1"))
    }

    @Test
    fun extractsOfConditionsAndRulesKeepTheirOwnMatchers() {
        fun code(
            text: String,
            pattern: String,
        ) = Condition.equals("raw", text).withOps(Ops().extract(pattern))
        val spec =
            MapperSpec
                .builder(orderSchema())
                .rule(Rule("order_id", "raw").extract("(b)=").`when`(Condition.all(listOf(code("1", "a=(.)"), code("1", "x|b=(.)|y")))))
                .rule(Rule("order_id", "raw").extract("(?:a)=(.)").`when`(code("2", "(?:x|y|b)=(.)")))
                .build()
        val record = record("raw" to "a=1 b=2")
        val mapped = spec.mapWithScratch(record, Context(), spec.scratch())
        assertEquals(str("1"), mapped.get("order_id"))
        assertEquals(spec.map(record), mapped)
    }

    @Test
    fun conditionsThatCannotBeTestedFailTheBuild() {
        val exists = Condition.exists("kind")
        for ((condition, argument) in listOf(
            Condition.all(emptyList()) to ("when.all" to ""),
            Condition.any(emptyList()) to ("when.any" to ""),
            Condition.all(listOf(exists, Condition.any(emptyList()))) to ("when.any" to ""),
            Condition.compare("load", Comparison.LESS_OR_EQUAL, "90%") to ("when.lte" to "90%"),
            exists.withOps(Ops().trim()) to ("when.via" to ""),
            Condition.all(listOf(exists)).withOps(Ops().trim()) to ("when.via" to ""),
            Condition.equals("kind", "a").withOps(Ops().splitAll(',')) to ("split.index" to ""),
        )) {
            val err = assertFailsWith<SpecException.InvalidArgument> { applies(condition) }
            assertEquals(argument, err.name to err.value)
        }
    }

    @Test
    fun explainRecordsTheTestsMadeAndTheirSteps() {
        val paid = Condition.equals("state", "paid").withOps(Ops().trim())
        val spec =
            MapperSpec
                .builder(orderSchema())
                .rule(Rule.constant("paid", "true").`when`(Condition.all(listOf(paid, Condition.exists("total")))))
                .rule(
                    Rule.constant("paid", "false").`when`(
                        Condition.any(listOf(Condition.equals("state", " open "), Condition.exists("state"))),
                    ),
                ).build()
        val field = spec.explain(record("state" to " open ")).second.field("paid")!!
        assertEquals(listOf(0 to false, 1 to true), field.conditions.map { it.rule to it.holds })
        assertEquals(listOf(listOf(ExplainStep("trim", "open")), emptyList()), field.conditions.map { it.steps })
        assertTrue(field.reads[0].steps.isEmpty())
    }

    @Test
    fun explainRecordsTheConditionOfEachRuleTried() {
        val spec = paymentSpec()
        val record = record("kind" to "capture", "charged" to "9")
        val (mapped, explain) = spec.explain(record)
        assertEquals(spec.map(record), mapped)

        fun conditions(name: String) = explain.field(name)!!.conditions.map { Triple(it.field, it.text, it.holds) }
        assertEquals(listOf(Triple("kind", "capture", false), Triple("kind", "capture", true)), conditions("amount"))
        assertEquals(listOf(Triple("sku", null, false), Triple("qty", null, true)), conditions("quantity"))
        assertEquals(listOf(Triple("kind", "capture", false)), conditions("paid"))
        assertTrue(conditions("order_id").isEmpty())

        fun reads(name: String) = explain.field(name)!!.reads.map(ExplainRead::source)
        assertEquals(listOf<ExplainSource>(ExplainSource.Field("charged")), reads("amount"))
        assertEquals(listOf<ExplainSource>(ExplainSource.Constant), reads("paid"))
    }

    private class Events : Recorder {
        val events = ArrayList<String>()

        override fun classifier() {
            events.add("classifier")
        }

        override fun classified(
            rule: Int?,
            values: List<Pair<String, String>>,
        ) {
            events.add("classified $rule $values")
        }

        override fun field(name: String) {
            events.add("field $name")
        }

        override fun condition(
            rule: Int,
            field: String,
            text: String?,
        ) {
            events.add("condition $rule $field $text")
        }

        override fun tested(holds: Boolean) {
            events.add("tested $holds")
        }

        override fun read(
            field: String,
            text: String?,
        ) {
            events.add("read $field $text")
        }

        override fun constant(value: String) {
            events.add("constant \"$value\"")
        }

        override fun template(
            template: String,
            text: String,
        ) {
            events.add("template \"$template\" \"$text\"")
        }

        override fun items(field: String) {
            events.add("items $field")
        }

        override fun element(
            index: Int,
            text: String,
        ) {
            events.add("element $index $text")
        }

        override fun step(
            op: CompiledOp,
            output: String?,
        ) {
            events.add("step ${op.name} $output")
        }

        override fun coerced(value: Value?) {
            events.add("coerced $value")
        }
    }

    @Test
    fun recorderReceivesReadsOpsAndConversionsInOrder() {
        val schema = OutputSchema.builder("order", 1).field(Field("quantity", Type.INT)).field(Field("order_id", Type.STRING)).build()
        val spec =
            MapperSpec
                .builder(schema)
                .rule(Rule.coalesce("quantity", listOf("qty", "count")).trim().split(' ', 0).fallback("n"))
                .rule(Rule.constant("order_id", "").emptyAsNone())
                .build()
        val record = record("count" to " x pcs", "n" to "4")
        val events = Events()
        val mapped = spec.run(record, Context(), events, null)
        assertEquals(spec.map(record), mapped)
        assertEquals(
            listOf(
                "field quantity",
                "read qty null",
                "read count  x pcs",
                "step trim x pcs",
                "step split x",
                "coerced null",
                "read n 4",
                "step trim 4",
                "step split 4",
                "coerced ${Value.Int(4)}",
                "field order_id",
                "constant \"\"",
                "step empty_as_none null",
            ),
            events.events,
        )
    }

    private fun explained(
        source: ExplainSource,
        text: String?,
        steps: List<Pair<String, String?>>,
        value: Value?,
    ): ExplainRead =
        ExplainRead(source, text).apply {
            for ((op, output) in steps) push(ExplainStep(op, output))
            if (value != null) setValue(value)
        }

    private fun explainedField(
        name: String,
        vararg reads: ExplainRead,
    ): ExplainField = ExplainField(name).apply { reads.forEach(::push) }

    @Test
    fun explainRecordsReadsOpOutputsAndConversions() {
        val schema =
            OutputSchema
                .builder("order", 3)
                .field(Field("quantity", Type.INT))
                .field(Field("amount", Type.FLOAT))
                .field(Field("currency", Type.STRING))
                .field(Field("paid", Type.BOOL))
                .build()
        val spec =
            MapperSpec
                .builder(schema)
                .rule(Rule.coalesce("quantity", listOf("qty", "count")).trim().split(' ', 0).fallback("n"))
                .rule(Rule("amount", "total").via(Cents).fallback("subtotal"))
                .rule(Rule.constant("currency", "usd").lookup(listOf("usd" to "USD")))
                .build()
        val record = record("count" to " x pcs", "n" to "4", "total" to "12.50", "paid" to "yes")
        val (mapped, explain) = spec.explain(record)
        assertEquals(spec.map(record), mapped)
        assertEquals("order" to 3L, explain.schema to explain.version)
        fun field(name: String) = ExplainSource.Field(name)
        assertEquals(
            listOf(
                explainedField(
                    "quantity",
                    explained(field("qty"), null, emptyList(), null),
                    explained(field("count"), " x pcs", listOf("trim" to "x pcs", "split" to "x"), null),
                    explained(field("n"), "4", listOf("trim" to "4", "split" to "4"), Value.Int(4)),
                ),
                explainedField(
                    "amount",
                    explained(field("total"), "12.50", listOf("cents" to null), null),
                    explained(field("subtotal"), null, emptyList(), null),
                ),
                explainedField("currency", explained(ExplainSource.Constant, "usd", listOf("lookup" to "USD"), str("USD"))),
                explainedField("paid", explained(field("paid"), "yes", emptyList(), null)),
            ),
            explain.fields,
        )
    }

    @Test
    fun defaultAppliesOnlyWhenNoSourceTextIsRead() {
        val schema = OutputSchema.builder("event", 1).field(Field("outcome", Type.STRING)).field(Field("attempts", Type.INT)).build()
        val spec =
            MapperSpec
                .builder(schema)
                .rule(Rule("outcome", "error").lookupWith(listOf("" to "unused"), Unmatched.Value("failure")).default("success"))
                .rule(Rule("attempts", "tries").fallback("retries").extract("^(\\d+)$").default("0"))
                .build()
        data class Case(
            val fields: Array<Pair<String, String>>,
            val outcome: String?,
            val attempts: Long?,
            val emptied: List<EmptiedField>,
        )
        val cases =
            listOf(
                Case(arrayOf(), "success", 0, emptyList()),
                Case(arrayOf("error" to "AccessDenied", "retries" to "3"), "failure", 3, emptyList()),
                Case(arrayOf("tries" to "x"), "success", null, listOf(EmptiedField("attempts", "extract"))),
            )
        for (case in cases) {
            val mapped = spec.map(record(*case.fields))
            assertEquals(case.outcome?.let(::str), mapped.get("outcome"))
            assertEquals(case.attempts?.let(Value::Int), mapped.get("attempts"))
            assertEquals(case.emptied, mapped.emptied)
        }
    }

    @Test
    fun rejectsADefaultThatDoesNotConvertToTheFieldType() {
        val err =
            assertFailsWith<SpecException.InvalidArgument> {
                MapperSpec.builder(orderSchema()).rule(Rule("quantity", "qty").default("one")).build()
            }
        assertEquals("default" to "one", err.name to err.value)
    }

    @Test
    fun explainRecordsTheFieldsOfATemplateAndTheTextItWrites() {
        val spec =
            MapperSpec
                .builder(orderSchema())
                .rule(Rule.template("order_id", "{region}-{number}").trim())
                .rule(Rule.template("amount", "{whole}.{cents}"))
                .explicitRules()
                .build()
        val record = record("region" to "EU", "number" to "7 ", "whole" to "12")
        val (mapped, explain) = spec.explain(record)
        assertEquals(spec.map(record), mapped)
        assertEquals(
            explainedField(
                "order_id",
                explained(ExplainSource.Field("region"), "EU", emptyList(), null),
                explained(ExplainSource.Field("number"), "7 ", emptyList(), null),
                explained(ExplainSource.Template("{region}-{number}"), "EU-7 ", listOf("trim" to "EU-7"), Value.Str("EU-7")),
            ),
            explain.field("order_id"),
        )
        assertEquals(
            explainedField(
                "amount",
                explained(ExplainSource.Field("whole"), "12", emptyList(), null),
                explained(ExplainSource.Field("cents"), null, emptyList(), null),
            ),
            explain.field("amount"),
        )
    }

    @Test
    fun explainRecordsADefaultAsAConstantRead() {
        val spec = MapperSpec.builder(orderSchema()).rule(Rule("quantity", "qty").trim().default("1")).explicitRules().build()
        val (mapped, explain) = spec.explain(FieldRecord())
        assertEquals(spec.map(FieldRecord()), mapped)
        assertEquals(
            explainedField(
                "quantity",
                explained(ExplainSource.Field("qty"), null, emptyList(), null),
                explained(ExplainSource.Constant, "1", emptyList(), Value.Int(1)),
            ),
            explain.field("quantity"),
        )
    }

    @Test
    fun ipAddressesKeepTheirVersion() {
        val v6 = IpAddress.parse("::ffff:1.2.3.4")!!
        assertTrue(v6 is java.net.Inet6Address)
        assertEquals(InetAddress.getByName("1.2.3.4"), IpAddress.parse("1.2.3.4"))
    }

    @Test
    fun backtrackStepsAcceptAndBoundPatternsOfEachOp() {
        fun map(
            rule: Rule,
            steps: Long,
            text: String,
        ): Mapped {
            val spec = MapperSpec.builder(orderSchema()).rule(rule).backtrackSteps(steps).build()
            return spec.map(record("message" to text))
        }
        val rule = Rule("order_id", "message")
        val extract = rule.extract("""(\w+)(?= HOST)""")
        val replace = rule.replace("""(?<=\d)(?<d>\d)(?!\d)""", "<\${d}>")
        val classify =
            rule.classify(
                listOf("fatal" to "a", "login(?!.*success)" to "b", "login" to "c", """(\w)\1""" to "d"),
            )
        for (op in listOf(extract, replace, classify)) {
            assertFailsWith<SpecException.InvalidPattern> { map(op, 0, "") }
        }
        for ((op, text, expected) in listOf(
            Triple(extract, "a kim HOST", "kim"),
            Triple(extract, "a kim", null),
            Triple(replace, "12 3 456", "1<2> 3 45<6>"),
            Triple(replace, "a", "a"),
            Triple(classify, "login failed", "b"),
            Triple(classify, "login success", "c"),
            Triple(classify, "fatal login", "a"),
            Triple(classify, "book", "d"),
            Triple(classify, "ok", null),
        )) {
            assertEquals(expected?.let { Value.Str(it) }, map(op, 10_000, text).get("order_id"), text)
        }
        for ((op, text, by) in listOf(
            Triple(extract, "word ".repeat(1000), "extract"),
            Triple(replace, "12 ".repeat(1000), "replace"),
            Triple(classify, "login success ".repeat(1000), "classify"),
        )) {
            val mapped = map(op, 1000, text)
            assertNull(mapped.get("order_id"))
            assertEquals(listOf(EmptiedField("order_id", by)), mapped.emptied)
        }
        assertFailsWith<SpecException.InvalidArgument> { map(rule.replace("(?=a)b*", "c"), 1000, "") }
        val withoutGroup = assertFailsWith<SpecException.InvalidPattern> { map(rule.extract("(?=a)b"), 1000, "") }
        assertEquals(PatternErrorKind.CAPTURE_GROUPS, withoutGroup.kind)
    }
}
