package io.github.charminggroot.moldette.mapper

import io.github.charminggroot.moldette.core.Timestamp
import java.time.LocalDateTime
import java.time.ZoneOffset

/** Values the `timestamp` op uses for what a format does not read. */
@ConsistentCopyVisibility
public data class TimestampDefaults private constructor(
    internal val year: Int?,
    internal val offset: String?,
) {
    public constructor() : this(null, null)

    /** The year of a text whose format reads no year. The build fails outside -9999 to 9999. */
    public fun year(year: Int): TimestampDefaults = copy(year = year)

    /**
     * The UTC offset, written `+HH:MM` or `-HH:MM`, of a text whose format
     * reads no offset; without it the text is read as UTC. The build fails on
     * any other form and on an offset of a day or more.
     */
    public fun offset(offset: String): TimestampDefaults = copy(offset = offset)

    internal fun compile(): Pair<Int?, Int> {
        if (year != null && year !in -9999..9999) throw invalidArgument("timestamp.year", year.toString())
        val offsetSeconds =
            if (offset == null) 0 else parseOffset(offset) ?: throw invalidArgument("timestamp.offset", offset)
        return year to offsetSeconds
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
    }
}

/** Reads a text with the first of its formats that matches it. */
internal class TimeReader(
    private val formats: List<FormatItem>,
    private val year: Int?,
    private val offset: Int,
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
        return when {
            parsed.year == null && year != null -> {
                parsed.setYear(year)
                TimeParser.complete(parsed, offset)
            }
            parsed.year == null && reference != null -> nearestYear(parsed, reference)
            else -> TimeParser.complete(parsed, offset)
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
            val time = TimeParser.complete(copy, offset) ?: continue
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
