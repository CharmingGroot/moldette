package io.github.charminggroot.moldette.mapper

import io.github.charminggroot.moldette.core.Context
import io.github.charminggroot.moldette.core.ExplainField
import io.github.charminggroot.moldette.core.ExplainRead
import io.github.charminggroot.moldette.core.ExplainSource
import io.github.charminggroot.moldette.core.ExplainStep
import io.github.charminggroot.moldette.core.Field
import io.github.charminggroot.moldette.core.FieldRecord
import io.github.charminggroot.moldette.core.OutputSchema
import io.github.charminggroot.moldette.core.SpecException
import io.github.charminggroot.moldette.core.Timestamp
import io.github.charminggroot.moldette.core.Type
import io.github.charminggroot.moldette.core.Value
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFailsWith
import kotlin.test.assertNotNull

/** The `timestamp` tests of the Rust mapper. */
class TimestampTest {
    private val logTime = "[day]/[month repr:short]/[year]:[hour]:[minute]:[second] [offset_hour][offset_minute]"
    private val localTime = "[year]-[month]-[day] [hour]:[minute]:[second]"
    private val unixTime = "[unix_timestamp]"
    private val syslogTime = "[month repr:short] [day padding:space] [hour]:[minute]:[second]"

    private fun orderSchema(): OutputSchema =
        OutputSchema
            .builder("order", 1)
            .field(Field("order_id", Type.STRING).required())
            .field(Field("quantity", Type.INT))
            .field(Field("amount", Type.FLOAT))
            .field(Field("paid", Type.BOOL))
            .field(Field("ordered_at", Type.TIMESTAMP))
            .build()

    private fun record(vararg fields: Pair<String, String>): FieldRecord =
        FieldRecord().apply { for ((name, value) in fields) insert(name, value) }

    private fun ts(
        seconds: Long,
        offset: Int,
    ): Value = Value.Timestamp(Timestamp.of(seconds, 0, offset)!!)

    private fun mapWith(
        rule: Rule,
        vararg fields: Pair<String, String>,
    ) = MapperSpec.builder(orderSchema()).rule(rule).build().map(record(*fields))

    @Test
    fun timestampTriesFormatsInOrderAndKeepsTheOffset() {
        val spec = MapperSpec.builder(orderSchema()).rule(Rule("ordered_at", "at").timestamp(listOf(logTime, localTime, unixTime))).build()
        val cases =
            listOf(
                "14/Nov/2023:22:13:20 +0900" to ts(1_699_967_600, 9 * 60 * 60),
                "2023-11-14 22:13:20" to ts(1_700_000_000, 0),
                "1700000000" to ts(1_700_000_000, 0),
                "2023-11-14T22:13:20Z" to null,
                "2023-02-30 00:00:00" to null,
                "253402300800" to null,
            )
        for ((text, expected) in cases) assertEquals(expected, spec.map(record("at" to text)).get("ordered_at"), text)
    }

    @Test
    fun timestampOpWritesRfc3339Text() {
        val cases =
            listOf(
                Triple(Rule("order_id", "raw").timestamp(listOf(localTime)), "2023-11-14 22:13:20", "2023-11-14T22:13:20Z"),
                Triple(Rule("order_id", "raw").timestamp(listOf(localTime)).split('T', 0), "2023-11-14 22:13:20", "2023-11-14"),
                Triple(Rule("order_id", "raw").timestamp(listOf(unixTime)), "253402300800", null),
            )
        for ((rule, text, expected) in cases) {
            val mapped = mapWith(rule, "raw" to text)
            assertEquals(expected?.let { Value.Str(it) }, mapped.get("order_id"), text)
            assertEquals(if (expected == null) 1 else 0, mapped.emptied.size, text)
        }
    }

    @Test
    fun referenceTimeGivesTheNearestYearToAFormatWithoutOne() {
        fun spec(defaults: TimestampDefaults) =
            MapperSpec
                .builder(orderSchema())
                .rule(Rule("ordered_at", "at").timestampWith(listOf(syslogTime, logTime), defaults))
                .rule(Rule("order_id", "at").timestampWith(listOf(syslogTime), defaults))
                .build()
        val newYear = 1_704_067_200L
        data class Case(
            val defaults: TimestampDefaults,
            val reference: Long,
            val text: String,
            val expected: Value,
        )
        val cases =
            listOf(
                Case(TimestampDefaults(), newYear + 30, "Dec 31 23:59:50", ts(newYear - 10, 0)),
                Case(TimestampDefaults(), newYear + 30, "Jan  1 00:00:20", ts(newYear + 20, 0)),
                Case(TimestampDefaults(), newYear - 10, "Jan  1 00:00:10", ts(newYear + 10, 0)),
                Case(TimestampDefaults().offset("+09:00"), newYear + 30, "Jan  1 09:00:20", ts(newYear + 20, 9 * 60 * 60)),
                Case(TimestampDefaults().year(2023), newYear + 30, "Jan  1 00:00:20", ts(1_672_531_220, 0)),
                Case(TimestampDefaults(), 1_740_787_200, "Feb 29 00:00:00", ts(1_709_164_800, 0)),
                Case(TimestampDefaults(), 1_900_000_000, "14/Nov/2023:22:13:20 +0900", ts(1_699_967_600, 9 * 60 * 60)),
            )
        for (case in cases) {
            val spec = spec(case.defaults)
            val record = record("at" to case.text)
            val context = Context.withReference(Timestamp.of(case.reference, 0, 0)!!)
            val mapped = spec.mapWith(record, context)
            assertEquals(case.expected, mapped.get("ordered_at"), case.text)
            if (case.text.first().isLetter()) assertNotNull(mapped.get("order_id"), case.text)
            assertEquals(mapped, spec.explainWith(record, context).first)
        }
    }

    @Test
    fun timestampDefaultsFillTheYearAndOffsetAFormatDoesNotRead() {
        fun at(
            defaults: TimestampDefaults,
            text: String,
        ) = mapWith(Rule("ordered_at", "at").timestampWith(listOf(syslogTime, logTime), defaults), "at" to text).get("ordered_at")
        val cases =
            listOf(
                Triple(TimestampDefaults(), "Nov 14 22:13:20", null),
                Triple(TimestampDefaults().year(2023), "Nov 14 22:13:20", ts(1_700_000_000, 0)),
                Triple(TimestampDefaults().year(2023).offset("+09:00"), "Nov 14 22:13:20", ts(1_699_967_600, 9 * 60 * 60)),
                Triple(TimestampDefaults().year(2023).offset("-05:30"), "Nov 14 22:13:20", ts(1_700_019_800, -(5 * 60 * 60 + 30 * 60))),
                Triple(TimestampDefaults().year(2023), "Feb 29 00:00:00", null),
                Triple(TimestampDefaults().year(2024), "Feb 29 00:00:00", ts(1_709_164_800, 0)),
                Triple(TimestampDefaults().year(1999).offset("-05:00"), "14/Nov/2023:22:13:20 +0900", ts(1_699_967_600, 9 * 60 * 60)),
            )
        for ((defaults, text, expected) in cases) assertEquals(expected, at(defaults, text), "$defaults $text")
    }

    @Test
    fun timeZoneReadsTheOffsetOfTheLocalTimeAndResolvesTransitionsCompatibly() {
        fun at(
            zone: String,
            text: String,
        ) = mapWith(
            Rule("ordered_at", "at").timestampWith(
                listOf(
                    "[year]-[month]-[day] [hour]:[minute]",
                    "[year]-[month]-[day]",
                    "[year]-[month]-[day] [hour]:[minute] [offset_hour]:[offset_minute]",
                ),
                TimestampDefaults().timeZone(zone),
            ),
            "at" to text,
        ).get("ordered_at")
        val cases =
            listOf(
                Triple("Europe/Berlin", "2026-01-15 12:00", ts(1_768_474_800, 3600)),
                Triple("Europe/Berlin", "2026-07-15 12:00", ts(1_784_109_600, 7200)),
                Triple("Europe/Berlin", "2026-03-29 02:30", ts(1_774_747_800, 7200)),
                Triple("Europe/Berlin", "2026-10-25 02:30", ts(1_792_888_200, 7200)),
                Triple("America/New_York", "2026-11-01 01:30", ts(1_793_511_000, -14400)),
                Triple("Atlantic/Azores", "2026-03-29", ts(1_774_746_000, 0)),
                Triple("Atlantic/Azores", "2026-10-25 00:30", ts(1_792_888_200, 0)),
                Triple("Europe/Berlin", "2026-07-15 12:00 +09:00", ts(1_784_084_400, 9 * 60 * 60)),
            )
        for ((zone, text, expected) in cases) assertEquals(expected, at(zone, text), "$zone $text")
    }

    @Test
    fun timeZoneTakesAnExactDatabaseNameAndNoOffset() {
        fun build(defaults: TimestampDefaults) =
            MapperSpec.builder(orderSchema()).rule(Rule("ordered_at", "at").timestampWith(listOf(localTime), defaults)).build()
        for (name in listOf("europe/berlin", "+01:00", "GMT+1", "Etc/Unknown", "Europe/Atlantis", "")) {
            val err = assertFailsWith<SpecException.InvalidArgument>(name) { build(TimestampDefaults().timeZone(name)) }
            assertEquals("timestamp.time_zone" to name, err.name to err.value)
        }
        val err =
            assertFailsWith<SpecException.InvalidArgument> {
                build(TimestampDefaults().offset("+01:00").timeZone("Europe/Berlin"))
            }
        assertEquals("timestamp.time_zone" to "Europe/Berlin", err.name to err.value)
        build(TimestampDefaults().timeZone("Europe/Berlin"))
    }

    @Test
    fun findsFormatsThatCanReadTwoDigitsOfAYearWithoutTheCentury() {
        val cases =
            listOf(
                "[day].[month].[year repr:last_two]" to true,
                "[year base:iso_week repr:last_two]-W[week_number]-[weekday repr:monday]" to true,
                "[year repr:century][year base:iso_week repr:last_two]-W[week_number]-[weekday repr:monday]" to true,
                "[optional [[year repr:century]:]][year repr:last_two]-[month]-[day]" to true,
                "[first [[year]-[month]-[day]] [[year repr:last_two]-[month]-[day]]]" to true,
                "[first [[year repr:century]] [c]][year repr:last_two]" to true,
                "[first [[year repr:century]] [[year repr:last_two]]]-[month]-[day]" to true,
                "[day].[month].[year]" to false,
                "[year repr:last_two]/[year]" to false,
                "[day].[month].[year repr:century][year repr:last_two]" to false,
                "[year repr:last_two]/[year repr:century]" to false,
                "[year base:iso_week repr:century][year base:iso_week repr:last_two]-W[week_number]-[weekday repr:monday]" to false,
                "[optional [[year repr:last_two] ]][year]" to false,
                "[year repr:century]-[month]-[day]" to false,
                "[month]/[day] [hour]:[minute]" to false,
                "\\[year repr:last_two\\]" to false,
                "[first]" to false,
                "[year repr:last_two" to false,
            )
        for ((format, expected) in cases) assertEquals(expected, hasYearWithoutCentury(format), format)
    }

    @Test
    fun findsFormatsWithANameOfUtcAndNoOffset() {
        val cases =
            listOf(
                "[year]-[month]-[day]T[hour]:[minute]:[second]Z" to true,
                "[hour]:[minute] UTC" to true,
                "[hour]:[minute] (GMT)" to true,
                "[hour]:[minute][first [[offset_hour sign:mandatory]:[offset_minute]] [Z]]" to true,
                "[hour]:[minute][optional [Z]]" to true,
                "[first [[hour]:[minute]Z] [[hour]:[minute][offset_hour]]]" to true,
                "[hour]:[minute]" to false,
                "[hour]:[minute] GMT[offset_hour sign:mandatory]" to false,
                "[optional [UTC ]][hour][offset_hour]" to false,
                "[unix_timestamp]Z" to false,
                "Zone [hour]:[minute]" to false,
                "[hour]:[minute]z" to false,
                "[hour]:[minute] KST" to false,
                "[hour" to false,
            )
        for ((format, expected) in cases) assertEquals(expected, hasUtcNameWithoutOffset(format), format)
    }

    @Test
    fun twoDigitsOfAYearWithoutTheCenturyGiveNoYear() {
        val twoDigits = "[day].[month].[year repr:last_two]"
        val optionalCentury = "[optional [[year repr:century]:]][year repr:last_two]-[month]-[day]"
        val isoTwoDigits = "[year base:iso_week repr:last_two]-W[week_number]-[weekday repr:monday]"
        val isoWeek = "[year base:iso_week]-W[week_number]-[weekday repr:monday]"
        val december2026 = Timestamp.of(1_797_638_400, 0, 0)

        data class Case(val format: String, val defaults: TimestampDefaults, val reference: Timestamp?, val text: String, val expected: String?)

        fun year1999() = TimestampDefaults().year(1999)
        val cases =
            listOf(
                Case(twoDigits, TimestampDefaults(), null, "07.11.26", null),
                Case(twoDigits, year1999(), null, "07.11.26", "1999-11-07T00:00:00Z"),
                Case(twoDigits, year1999(), null, "07.11.99", "1999-11-07T00:00:00Z"),
                Case(twoDigits, TimestampDefaults(), december2026, "07.11.99", "2026-11-07T00:00:00Z"),
                Case(twoDigits, year1999(), null, "29.02.24", null),
                Case(twoDigits, TimestampDefaults(), december2026, "29.02.24", null),
                Case(optionalCentury, TimestampDefaults(), null, "20:26-11-07", "2026-11-07T00:00:00Z"),
                Case(optionalCentury, TimestampDefaults(), null, "26-11-07", null),
                Case(optionalCentury, year1999(), null, "26-11-07", "1999-11-07T00:00:00Z"),
                Case(isoTwoDigits, TimestampDefaults(), null, "26-W45-6", null),
                Case(isoTwoDigits, year1999(), null, "26-W45-6", null),
                Case(isoTwoDigits, TimestampDefaults(), december2026, "26-W45-6", null),
                Case(isoWeek, year1999(), null, "2026-W45-6", "2026-11-07T00:00:00Z"),
            )
        for (case in cases) {
            val spec = MapperSpec.builder(orderSchema()).rule(Rule("order_id", "at").timestampWith(listOf(case.format), case.defaults)).build()
            val context = case.reference?.let { Context.withReference(it) } ?: Context()
            assertEquals(
                case.expected?.let { Value.Str(it) },
                spec.mapWith(record("at" to case.text), context).get("order_id"),
                "${case.format} ${case.defaults} ${case.reference} ${case.text}",
            )
        }
    }

    @Test
    fun yearReadAsCenturyAndLastTwoDigitsIsKept() {
        val century = "[day].[month].[year repr:century][year repr:last_two]"
        val optionalCentury = "[optional [[year repr:century]:]][year repr:last_two]-[month]-[day]"
        val firstCentury = "[first [[year repr:century][year repr:last_two]] [[year repr:last_two]]]-[month]-[day]"
        val isoCentury = "[year base:iso_week repr:century][year base:iso_week repr:last_two]-W[week_number]-[weekday repr:monday]"
        val centuryOfTheWeekYear = "[year base:iso_week repr:century][year repr:last_two]-[month]-[day]"
        val december2026 = Timestamp.of(1_797_638_400, 0, 0)

        data class Case(val format: String, val defaults: TimestampDefaults, val reference: Timestamp?, val text: String, val date: String?)

        fun year(value: Int) = TimestampDefaults().year(value)
        val cases =
            listOf(
                Case(century, year(1999), null, "07.11.2026", "2026-11-07"),
                Case(century, year(1999), null, "29.02.2024", "2024-02-29"),
                Case(century, TimestampDefaults(), december2026, "07.11.1999", "1999-11-07"),
                Case(century, TimestampDefaults(), december2026, "29.02.2024", "2024-02-29"),
                Case(century, TimestampDefaults(), null, "07.11.2026", "2026-11-07"),
                Case(optionalCentury, year(1999), null, "20:26-11-07", "2026-11-07"),
                Case(optionalCentury, year(1999), null, "26-11-07", "1999-11-07"),
                Case(firstCentury, year(1999), null, "2026-11-07", "2026-11-07"),
                Case(firstCentury, year(1999), null, "26-11-07", "1999-11-07"),
                Case(isoCentury, year(1999), null, "2026-W45-6", "2026-11-07"),
                Case(isoCentury, TimestampDefaults(), december2026, "1999-W44-7", "1999-11-07"),
                Case(centuryOfTheWeekYear, year(1999), null, "2026-11-07", "1999-11-07"),
                Case(century, year(1999), null, "29.02.2023", null),
                Case(century, year(2024), null, "29.02.2023", null),
            )
        for (case in cases) {
            val spec = MapperSpec.builder(orderSchema()).rule(Rule("order_id", "at").timestampWith(listOf(case.format), case.defaults)).build()
            val context = case.reference?.let { Context.withReference(it) } ?: Context()
            assertEquals(
                case.date?.let { Value.Str("${it}T00:00:00Z") },
                spec.mapWith(record("at" to case.text), context).get("order_id"),
                "${case.format} ${case.defaults} ${case.reference} ${case.text}",
            )
        }
    }

    @Test
    fun timestampReadsADateAloneAsTheStartOfTheDay() {
        fun at(
            defaults: TimestampDefaults,
            text: String,
        ) = mapWith(Rule("ordered_at", "at").timestampWith(listOf("[year]-[month]-[day]", "[day]/[month]/[year]"), defaults), "at" to text)
            .get("ordered_at")
        val cases =
            listOf(
                Triple(TimestampDefaults(), "2023-11-14", ts(1_699_920_000, 0)),
                Triple(TimestampDefaults(), "14/11/2023", ts(1_699_920_000, 0)),
                Triple(TimestampDefaults().offset("+09:00"), "2023-11-14", ts(1_699_887_600, 9 * 60 * 60)),
                Triple(TimestampDefaults(), "2023-02-30", null),
            )
        for ((defaults, text, expected) in cases) assertEquals(expected, at(defaults, text), "$defaults $text")
    }

    @Test
    fun rejectsInvalidTimestampArguments() {
        val cases =
            listOf(
                Triple(Rule("ordered_at", "at").timestamp(listOf(localTime, "[year")), "timestamp.formats", "[year"),
                Triple(Rule("ordered_at", "at").timestamp(emptyList()), "timestamp.formats", ""),
                Triple(Rule("ordered_at", "at").timestampWith(listOf(localTime), TimestampDefaults().year(10_000)), "timestamp.year", "10000"),
                Triple(Rule("ordered_at", "at").timestampWith(listOf(localTime), TimestampDefaults().offset("09:00")), "timestamp.offset", "09:00"),
                Triple(Rule("ordered_at", "at").timestampWith(listOf(localTime), TimestampDefaults().offset("+24:00")), "timestamp.offset", "+24:00"),
            )
        for ((rule, name, value) in cases) {
            val err = assertFailsWith<SpecException.InvalidArgument> { MapperSpec.builder(orderSchema()).rule(rule).build() }
            assertEquals(name to value, err.name to err.value)
        }
    }

    @Test
    fun explainRecordsTheTextATimestampOpWrites() {
        val schema = OutputSchema.builder("order", 1).field(Field("ordered_at", Type.TIMESTAMP)).build()
        val spec = MapperSpec.builder(schema).rule(Rule("ordered_at", "at").trim().timestamp(listOf(localTime, unixTime)).fallback("placed")).build()
        val record = record("at" to " 253402300800", "placed" to "2023-11-14 22:13:20")
        val (mapped, explain) = spec.explain(record)
        assertEquals(spec.map(record), mapped)
        fun read(
            source: String,
            text: String,
            steps: List<Pair<String, String?>>,
            value: Value?,
        ) = ExplainRead(ExplainSource.Field(source), text).apply {
            steps.forEach { (op, output) -> push(ExplainStep(op, output)) }
            if (value != null) setValue(value)
        }
        val expected =
            ExplainField("ordered_at").apply {
                push(read("at", " 253402300800", listOf("trim" to "253402300800", "timestamp" to null), null))
                push(
                    read(
                        "placed",
                        "2023-11-14 22:13:20",
                        listOf("trim" to "2023-11-14 22:13:20", "timestamp" to "2023-11-14T22:13:20Z"),
                        ts(1_700_000_000, 0),
                    ),
                )
            }
        assertEquals(listOf(expected), explain.fields)
    }
}
