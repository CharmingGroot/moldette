package io.github.charminggroot.moldette.mapper

import io.github.charminggroot.moldette.core.Timestamp
import java.time.LocalDateTime
import java.time.ZoneOffset
import java.time.zone.ZoneRules
import java.time.zone.ZoneRulesProvider

/** Values the `timestamp` op uses for what a format does not read. */
@ConsistentCopyVisibility
public data class TimestampDefaults private constructor(
    internal val year: Int?,
    internal val offset: String?,
    internal val timeZone: String?,
) {
    public constructor() : this(null, null, null)

    /** The year of a text whose format reads no year. The build fails outside -9999 to 9999. */
    public fun year(year: Int): TimestampDefaults = copy(year = year)

    /**
     * The UTC offset, written `+HH:MM` or `-HH:MM`, of a text whose format
     * reads no offset; without it the text is read as UTC. The build fails on
     * any other form and on an offset of a day or more.
     */
    public fun offset(offset: String): TimestampDefaults = copy(offset = offset)

    /**
     * The IANA time zone, such as `Europe/Berlin`, of a text whose format
     * reads no offset (#208). A local time that occurs twice reads the
     * earlier offset, and one skipped by a transition moves forward by the
     * length of the gap, as ECMAScript Temporal's `compatible` does. The
     * build fails with [offset] and on a name that is not exactly one in the
     * time zone database of the JDK.
     */
    public fun timeZone(name: String): TimestampDefaults = copy(timeZone = name)

    internal fun compile(): Pair<Int?, Zone> {
        if (year != null && year !in -9999..9999) throw invalidArgument("timestamp.year", year.toString())
        val zone =
            when {
                offset != null && timeZone != null -> throw invalidArgument("timestamp.time_zone", timeZone)
                offset != null -> Zone.Fixed(parseOffset(offset) ?: throw invalidArgument("timestamp.offset", offset))
                timeZone != null -> namedZone(timeZone) ?: throw invalidArgument("timestamp.time_zone", timeZone)
                else -> Zone.Fixed(0)
            }
        return year to zone
    }

    private companion object {
        val OFFSET_FORMAT: FormatItem = parseTimeFormat("[offset_hour sign:mandatory]:[offset_minute]")

        fun parseOffset(text: String): Int? {
            val parsed = Parsed()
            val bytes = text.toByteArray(Charsets.UTF_8)
            if (TimeParser.parseItem(parsed, bytes, 0, OFFSET_FORMAT) != bytes.size) return null
            val seconds =
                try {
                    TimeParser.offset(parsed)
                } catch (e: Exception) {
                    return null
                }
            return seconds.takeIf { kotlin.math.abs(it) < 24 * 60 * 60 }
        }

        fun namedZone(name: String): Zone? {
            if (name !in ZoneRulesProvider.getAvailableZoneIds()) return null
            return Zone.Named(ZoneRulesProvider.getRules(name, false))
        }
    }
}

/**
 * Whether a branch of a `timestamp` format reads the last two digits of a
 * year without the century or the full year of the same calendar, in which
 * case the digits give no year (#289). The answer follows the structure of
 * the format, so a branch that no text can take counts as well. `false` for
 * a format that does not compile.
 */
public fun hasYearWithoutCentury(format: String): Boolean {
    val item =
        try {
            parseTimeFormat(format)
        } catch (e: FormatException) {
            return false
        }
    return yearDigits(item, false).second || yearDigits(item, true).second
}

/**
 * Whether a branch of a `timestamp` format has the word `Z`, `UTC` or `GMT` as
 * text and reads no offset, in which case the time takes the offset of the op
 * and the word is not used (#333). The answer follows the structure of the
 * format, so a branch that no text can take counts as well. `false` for a
 * format that does not compile.
 */
public fun hasUtcNameWithoutOffset(format: String): Boolean {
    val item =
        try {
            parseTimeFormat(format)
        } catch (e: FormatException) {
            return false
        }
    return (true to false) in utcBranches(item)
}

/** For each branch of the item, whether it has a name of UTC as text and whether it reads an offset. */
private fun utcBranches(item: FormatItem): Set<Pair<Boolean, Boolean>> =
    when (item) {
        is FormatItem.Literal -> setOf(namesUtc(String(item.bytes, Charsets.UTF_8)) to false)
        is FormatItem.Component -> setOf(false to readsOffset(item.component))
        is FormatItem.Compound ->
            item.items.fold(setOf(false to false)) { branches, next ->
                val nextBranches = utcBranches(next)
                branches.flatMapTo(HashSet()) { a -> nextBranches.map { b -> (a.first || b.first) to (a.second || b.second) } }
            }
        is FormatItem.Optional -> utcBranches(item.item) + (false to false)
        is FormatItem.First -> item.items.flatMapTo(HashSet(), ::utcBranches)
    }

private fun namesUtc(text: String): Boolean {
    val words = text.split { it !in 'a'..'z' && it !in 'A'..'Z' && it !in '0'..'9' }
    return words.any { it == "Z" || it == "UTC" || it == "GMT" }
}

private fun String.split(isSeparator: (Char) -> Boolean): List<String> =
    map { if (isSeparator(it)) ' ' else it }.joinToString("").split(' ')

private fun readsOffset(component: TimeComponent): Boolean =
    component is TimeComponent.OffsetHour || component is TimeComponent.UnixTimestamp

/**
 * Whether some branch of the item reads no part of the year, and whether
 * some branch reads its last two digits and no other part.
 */
private fun yearDigits(
    item: FormatItem,
    isoWeek: Boolean,
): Pair<Boolean, Boolean> =
    when (item) {
        is FormatItem.Component -> {
            val year = item.component as? TimeComponent.Year
            if (year != null && year.iso == isoWeek) false to (year.repr == TimeComponent.YearRepr.LAST_TWO) else true to false
        }
        is FormatItem.Compound -> {
            val parts = item.items.map { yearDigits(it, isoWeek) }
            parts.all { it.first } to (parts.all { it.first || it.second } && parts.any { it.second })
        }
        is FormatItem.Optional -> true to yearDigits(item.item, isoWeek).second
        is FormatItem.First -> {
            val parts = item.items.map { yearDigits(it, isoWeek) }
            if (parts.isEmpty()) true to false else parts.any { it.first } to parts.any { it.second }
        }
        is FormatItem.Literal -> true to false
    }

/** The offset of a local time whose format reads no offset. */
internal sealed interface Zone {
    fun assume(local: LocalDateTime): OffsetTime

    data class Fixed(
        val offsetSeconds: Int,
    ) : Zone {
        override fun assume(local: LocalDateTime): OffsetTime = OffsetTime(local, offsetSeconds)
    }

    class Named(
        private val rules: ZoneRules,
    ) : Zone {
        override fun assume(local: LocalDateTime): OffsetTime {
            val offsets = rules.getValidOffsets(local)
            if (offsets.isNotEmpty()) return OffsetTime(local, offsets[0].totalSeconds)
            val gap = rules.getTransition(local)
            return OffsetTime(local.plusSeconds(gap.duration.seconds), gap.offsetAfter.totalSeconds)
        }
    }
}

/** Reads a text with the first of its formats that matches it. */
internal class TimeReader(
    private val formats: List<FormatItem>,
    private val year: Int?,
    private val zone: Zone,
) {
    /** Like [read], when RFC 3339 can represent the time. */
    fun readRfc3339(
        text: String,
        reference: Timestamp?,
    ): OffsetTime? = read(text, reference)?.takeIf { it.rfc3339() != null }

    fun read(
        text: String,
        reference: Timestamp?,
    ): OffsetTime? {
        val bytes = text.toByteArray(Charsets.UTF_8)
        return formats.firstNotNullOfOrNull { parse(bytes, it, reference) }
    }

    private fun parse(
        bytes: ByteArray,
        format: FormatItem,
        reference: Timestamp?,
    ): OffsetTime? {
        val parsed = Parsed()
        if (TimeParser.parseItem(parsed, bytes, 0, format) != bytes.size) return null
        // A format that reads no time of day reads the start of the day.
        if (parsed.hour24 == null && parsed.hour12 == null) {
            parsed.setHour24(0)
            parsed.setMinute(0)
            parsed.setSecond(0)
        }
        val readsYear = parsed.year != null || (parsed.yearCentury != null && parsed.yearLastTwo != null)
        return when {
            !readsYear && year != null -> {
                parsed.setYear(year)
                TimeParser.complete(parsed, zone)
            }
            !readsYear && reference != null -> nearestYear(parsed, reference)
            else -> TimeParser.complete(parsed, zone)
        }
    }

    private fun nearestYear(
        parsed: Parsed,
        reference: Timestamp,
    ): OffsetTime? {
        if (reference.seconds !in MIN_SECONDS..MAX_SECONDS) return null
        val referenceYear = LocalDateTime.ofEpochSecond(reference.seconds, 0, ZoneOffset.UTC).year
        var best: OffsetTime? = null
        var bestDistance = Long.MAX_VALUE
        for (candidate in referenceYear - 1..referenceYear + 1) {
            val copy = parsed.copy()
            if (!copy.setYear(candidate)) continue
            val time = TimeParser.complete(copy, zone) ?: continue
            val distance = distanceNanos(time, reference.seconds)
            if (distance < bestDistance) {
                best = time
                bestDistance = distance
            }
        }
        return best
    }

    private fun distanceNanos(
        time: OffsetTime,
        referenceSeconds: Long,
    ): Long {
        val seconds = time.unixSeconds - referenceSeconds
        return kotlin.math.abs(seconds * 1_000_000_000L + time.local.nano)
    }

    private companion object {
        val MIN_SECONDS: Long = LocalDateTime.of(-9999, 1, 1, 0, 0).toEpochSecond(ZoneOffset.UTC)
        val MAX_SECONDS: Long = LocalDateTime.of(9999, 12, 31, 23, 59, 59).toEpochSecond(ZoneOffset.UTC)
    }
}
