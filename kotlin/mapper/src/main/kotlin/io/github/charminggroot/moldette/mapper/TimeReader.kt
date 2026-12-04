package io.github.charminggroot.moldette.mapper

import io.github.charminggroot.moldette.core.Timestamp
import java.math.BigInteger
import java.time.DayOfWeek
import java.time.LocalDate
import java.time.LocalDateTime
import java.time.ZoneOffset
import java.time.temporal.IsoFields

// Reads text with version 2 format descriptions as `Parsed` of the `time`
// crate (0.3.55, without `large-dates`) does, and writes the result as RFC 3339.

private const val MAX_YEAR = 9999
private val NANOS_PER_SECOND: BigInteger = BigInteger.valueOf(1_000_000_000)

/** A point in time as `OffsetDateTime` of the `time` crate: the local date and time and the offset. */
internal class OffsetTime(
    val local: LocalDateTime,
    val offsetSeconds: Int,
) {
    val unixSeconds: Long get() = local.toEpochSecond(ZoneOffset.UTC) - offsetSeconds

    /** RFC 3339 as the `time` crate writes it, or `null` when RFC 3339 cannot represent the time. */
    fun rfc3339(): String? {
        if (local.year !in 0..MAX_YEAR) return null
        if (offsetSeconds % 60 != 0 || kotlin.math.abs(offsetSeconds) / 3600 > 23) return null
        val out = StringBuilder()
        out.append(pad(local.year, 4)).append('-').append(pad(local.monthValue, 2)).append('-').append(pad(local.dayOfMonth, 2))
        out.append('T').append(pad(local.hour, 2)).append(':').append(pad(local.minute, 2)).append(':').append(pad(local.second, 2))
        if (local.nano != 0) out.append('.').append(pad(local.nano, 9).trimEnd('0'))
        if (offsetSeconds == 0) return out.append('Z').toString()
        val abs = kotlin.math.abs(offsetSeconds)
        out.append(if (offsetSeconds < 0) '-' else '+').append(pad(abs / 3600, 2)).append(':').append(pad(abs / 60 % 60, 2))
        return out.toString()
    }

    fun toTimestamp(): Timestamp? = Timestamp.of(unixSeconds, local.nano, offsetSeconds)

    private fun pad(
        value: Int,
        width: Int,
    ): String = value.toString().padStart(width, '0')
}

/** The components read from a text, each within the range `Parsed` allows. */
internal data class Parsed(
    var year: Int? = null,
    var yearCentury: Int? = null,
    var yearCenturyNegative: Boolean = false,
    var yearLastTwo: Int? = null,
    var isoYear: Int? = null,
    var isoYearCentury: Int? = null,
    var isoYearCenturyNegative: Boolean = false,
    var isoYearLastTwo: Int? = null,
    var month: Int? = null,
    var sundayWeekNumber: Int? = null,
    var mondayWeekNumber: Int? = null,
    var isoWeekNumber: Int? = null,
    /** Days from Monday, 0 to 6. */
    var weekday: Int? = null,
    var ordinal: Int? = null,
    var day: Int? = null,
    var hour24: Int? = null,
    var hour12: Int? = null,
    var hour12IsPm: Boolean? = null,
    var minute: Int? = null,
    var second: Int? = null,
    var subsecond: Int? = null,
    var offsetHour: Int? = null,
    var offsetMinute: Int? = null,
    var offsetSecond: Int? = null,
    var offsetIsNegative: Boolean = false,
    var unixTimestampNanos: BigInteger? = null,
) {
    fun setYear(value: Int): Boolean = inRange(value, -MAX_YEAR, MAX_YEAR) { year = it }

    fun setHour24(value: Int): Boolean = inRange(value, 0, 23) { hour24 = it }

    fun setMinute(value: Int): Boolean = inRange(value, 0, 59) { minute = it }

    fun setSecond(value: Int): Boolean = inRange(value, 0, 60) { second = it }

    private inline fun inRange(
        value: Int,
        min: Int,
        max: Int,
        set: (Int) -> Unit,
    ): Boolean {
        if (value !in min..max) return false
        set(value)
        return true
    }

    fun offsetMinuteSigned(): Int? = offsetMinute?.let { if (offsetIsNegative) -it else it }

    fun offsetSecondSigned(): Int? = offsetSecond?.let { if (offsetIsNegative) -it else it }
}

private class Insufficient : Exception()

private class OutOfRange : Exception()

internal object TimeParser {
    /** Parses `item` at the start of `input`; returns the position after it, or -1. */
    fun parseItem(
        parsed: Parsed,
        input: ByteArray,
        pos: Int,
        item: FormatItem,
    ): Int =
        when (item) {
            is FormatItem.Literal -> if (startsWith(input, pos, item.bytes)) pos + item.bytes.size else -1
            is FormatItem.Component -> parseComponent(parsed, input, pos, item.component)
            is FormatItem.Compound -> {
                val copy = parsed.copy()
                var at = pos
                for (sub in item.items) {
                    at = parseItem(copy, input, at, sub)
                    if (at < 0) break
                }
                if (at >= 0) copyInto(copy, parsed)
                at
            }
            is FormatItem.Optional -> parseItem(parsed, input, pos, item.item).let { if (it < 0) pos else it }
            is FormatItem.First -> {
                var result = if (item.items.isEmpty()) pos else -1
                for (sub in item.items) {
                    val at = parseItem(parsed, input, pos, sub)
                    if (at >= 0) {
                        result = at
                        break
                    }
                }
                result
            }
        }

    private fun copyInto(
        from: Parsed,
        to: Parsed,
    ) {
        to.year = from.year
        to.yearCentury = from.yearCentury
        to.yearCenturyNegative = from.yearCenturyNegative
        to.yearLastTwo = from.yearLastTwo
        to.isoYear = from.isoYear
        to.isoYearCentury = from.isoYearCentury
        to.isoYearCenturyNegative = from.isoYearCenturyNegative
        to.isoYearLastTwo = from.isoYearLastTwo
        to.month = from.month
        to.sundayWeekNumber = from.sundayWeekNumber
        to.mondayWeekNumber = from.mondayWeekNumber
        to.isoWeekNumber = from.isoWeekNumber
        to.weekday = from.weekday
        to.ordinal = from.ordinal
        to.day = from.day
        to.hour24 = from.hour24
        to.hour12 = from.hour12
        to.hour12IsPm = from.hour12IsPm
        to.minute = from.minute
        to.second = from.second
        to.subsecond = from.subsecond
        to.offsetHour = from.offsetHour
        to.offsetMinute = from.offsetMinute
        to.offsetSecond = from.offsetSecond
        to.offsetIsNegative = from.offsetIsNegative
        to.unixTimestampNanos = from.unixTimestampNanos
    }

    private fun startsWith(
        input: ByteArray,
        pos: Int,
        prefix: ByteArray,
    ): Boolean {
        if (pos + prefix.size > input.size) return false
        for (i in prefix.indices) if (input[pos + i] != prefix[i]) return false
        return true
    }

    private fun byteAt(
        input: ByteArray,
        pos: Int,
    ): Int = if (pos < input.size) input[pos].toInt() and 0xFF else -1

    private fun digitAt(
        input: ByteArray,
        pos: Int,
    ): Int = byteAt(input, pos).let { if (it in '0'.code..'9'.code) it - '0'.code else -1 }

    /** A number and the position after it. */
    private class Num(
        val value: Long,
        val end: Int,
    )

    /** `n_to_m_digits`: at least `n` and at most `m` digits. */
    private fun digits(
        input: ByteArray,
        pos: Int,
        n: Int,
        m: Int,
    ): Num? {
        var at = pos
        var value = 0L
        for (i in 0..<m) {
            val d = digitAt(input, at)
            if (d < 0) {
                if (i < n) return null
                break
            }
            value = value * 10 + d
            at++
        }
        return Num(value, at)
    }

    /** `n_to_m_digits_padded`. */
    private fun padded(
        input: ByteArray,
        pos: Int,
        n: Int,
        m: Int,
        padding: Padding,
    ): Num? =
        when (padding) {
            Padding.NONE -> digits(input, pos, 1, m)
            Padding.ZERO -> digits(input, pos, n, m)
            Padding.SPACE -> {
                var at = pos
                var width = 0
                while (width < n - 1 && byteAt(input, at) == ' '.code) {
                    width++
                    at++
                }
                digits(input, at, n - width, m - width)
            }
        }

    /** Returns the sign (`-1`, `1` or `0` without one) and the position after it. */
    private fun sign(
        input: ByteArray,
        pos: Int,
    ): Pair<Int, Int> =
        when (byteAt(input, pos)) {
            '-'.code -> -1 to pos + 1
            '+'.code -> 1 to pos + 1
            else -> 0 to pos
        }

    private val MONTHS = listOf("Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec")
    private val MONTH_RESTS = listOf("uary", "ruary", "ch", "il", "", "e", "y", "ust", "tember", "ober", "ember", "ember")
    private val WEEKDAYS = listOf("Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun")
    private val WEEKDAY_RESTS = listOf("day", "sday", "nesday", "rsday", "day", "urday", "day")

    private fun asciiUpper(b: Int): Int = if (b in 'a'.code..'z'.code) b - 32 else b

    private fun asciiLower(b: Int): Int = if (b in 'A'.code..'Z'.code) b + 32 else b

    /** Matches a three-letter name; case-insensitively the first letter is uppercased and the others lowercased. */
    private fun shortName(
        input: ByteArray,
        pos: Int,
        names: List<String>,
        caseSensitive: Boolean,
    ): Int {
        if (pos + 3 > input.size) return -1
        val a = byteAt(input, pos)
        val b = byteAt(input, pos + 1)
        val c = byteAt(input, pos + 2)
        val (x, y, z) = if (caseSensitive) Triple(a, b, c) else Triple(asciiUpper(a), asciiLower(b), asciiLower(c))
        return names.indexOfFirst { it[0].code == x && it[1].code == y && it[2].code == z }
    }

    private fun restOfName(
        input: ByteArray,
        pos: Int,
        rest: String,
        caseSensitive: Boolean,
    ): Int {
        if (pos + rest.length > input.size) return -1
        for (i in rest.indices) {
            val b = byteAt(input, pos + i)
            val ok = if (caseSensitive) b == rest[i].code else asciiLower(b) == asciiLower(rest[i].code)
            if (!ok) return -1
        }
        return pos + rest.length
    }

    private fun parseComponent(
        parsed: Parsed,
        input: ByteArray,
        pos: Int,
        component: TimeComponent,
    ): Int =
        when (component) {
            is TimeComponent.Day ->
                padded(input, pos, 2, 2, component.padding)?.takeIf { it.value in 1..31 }?.let {
                    parsed.day = it.value.toInt()
                    it.end
                } ?: -1
            is TimeComponent.MonthNumerical ->
                padded(input, pos, 2, 2, component.padding)?.takeIf { it.value in 1..12 }?.let {
                    parsed.month = it.value.toInt()
                    it.end
                } ?: -1
            is TimeComponent.MonthName -> {
                val index = shortName(input, pos, MONTHS, component.caseSensitive)
                if (index < 0) {
                    -1
                } else {
                    val end = if (component.long) restOfName(input, pos + 3, MONTH_RESTS[index], component.caseSensitive) else pos + 3
                    if (end >= 0) parsed.month = index + 1
                    end
                }
            }
            is TimeComponent.Ordinal ->
                padded(input, pos, 3, 3, component.padding)?.takeIf { it.value in 1..366 }?.let {
                    parsed.ordinal = it.value.toInt()
                    it.end
                } ?: -1
            is TimeComponent.WeekdayName -> {
                val index = shortName(input, pos, WEEKDAYS, component.caseSensitive)
                if (index < 0) {
                    -1
                } else {
                    val end = if (component.long) restOfName(input, pos + 3, WEEKDAY_RESTS[index], component.caseSensitive) else pos + 3
                    if (end >= 0) parsed.weekday = index
                    end
                }
            }
            is TimeComponent.WeekdayNumber -> {
                val b = byteAt(input, pos)
                if (b < 0) {
                    -1
                } else {
                    val digit = (b - '0'.code - (if (component.oneIndexed) 1 else 0)) and 0xFF
                    if (digit > 6) {
                        -1
                    } else {
                        parsed.weekday = if (component.fromSunday) (digit + 6) % 7 else digit
                        pos + 1
                    }
                }
            }
            is TimeComponent.WeekNumber -> {
                val num = padded(input, pos, 2, 2, component.padding)
                val value = num?.value?.toInt()
                when {
                    num == null || value == null -> -1
                    component.repr == TimeComponent.WeekRepr.ISO && value !in 1..53 -> -1
                    value > 53 -> -1
                    else -> {
                        when (component.repr) {
                            TimeComponent.WeekRepr.ISO -> parsed.isoWeekNumber = value
                            TimeComponent.WeekRepr.SUNDAY -> parsed.sundayWeekNumber = value
                            TimeComponent.WeekRepr.MONDAY -> parsed.mondayWeekNumber = value
                        }
                        num.end
                    }
                }
            }
            is TimeComponent.Year -> parseYear(parsed, input, pos, component)
            is TimeComponent.Hour ->
                padded(input, pos, 2, 2, component.padding)?.let {
                    val value = it.value.toInt()
                    when {
                        component.twelve && value in 1..12 -> {
                            parsed.hour12 = value
                            it.end
                        }
                        !component.twelve && value in 0..23 -> {
                            parsed.hour24 = value
                            it.end
                        }
                        else -> -1
                    }
                } ?: -1
            is TimeComponent.Minute ->
                padded(input, pos, 2, 2, component.padding)?.takeIf { it.value in 0..59 }?.let {
                    parsed.minute = it.value.toInt()
                    it.end
                } ?: -1
            is TimeComponent.Period -> {
                if (pos + 2 > input.size) {
                    -1
                } else {
                    val a = byteAt(input, pos)
                    val b = byteAt(input, pos + 1)
                    val pm =
                        if (component.upper && component.caseSensitive) {
                            when {
                                a == 'A'.code && b == 'M'.code -> false
                                a == 'P'.code && b == 'M'.code -> true
                                else -> null
                            }
                        } else {
                            when {
                                asciiLower(a) == 'a'.code && asciiLower(b) == 'm'.code -> false
                                asciiLower(a) == 'p'.code && asciiLower(b) == 'm'.code -> true
                                else -> null
                            }
                        }
                    if (pm == null) {
                        -1
                    } else {
                        parsed.hour12IsPm = pm
                        pos + 2
                    }
                }
            }
            is TimeComponent.Second ->
                padded(input, pos, 2, 2, component.padding)?.takeIf { it.value in 0..60 }?.let {
                    parsed.second = it.value.toInt()
                    it.end
                } ?: -1
            is TimeComponent.Subsecond -> parseSubsecond(parsed, input, pos, component.digits)
            is TimeComponent.OffsetHour -> {
                val (sign, at) = sign(input, pos)
                val num = padded(input, at, 2, 2, component.padding)
                when {
                    num == null -> -1
                    sign == 0 && component.signMandatory -> -1
                    num.value > 25 -> -1
                    else -> {
                        parsed.offsetHour = if (sign < 0) -num.value.toInt() else num.value.toInt()
                        parsed.offsetIsNegative = sign < 0
                        num.end
                    }
                }
            }
            is TimeComponent.OffsetMinute ->
                padded(input, pos, 2, 2, component.padding)?.takeIf { it.value in 0..59 }?.let {
                    parsed.offsetMinute = it.value.toInt()
                    it.end
                } ?: -1
            is TimeComponent.OffsetSecond ->
                padded(input, pos, 2, 2, component.padding)?.takeIf { it.value in 0..59 }?.let {
                    parsed.offsetSecond = it.value.toInt()
                    it.end
                } ?: -1
            is TimeComponent.Ignore -> if (pos + component.count <= input.size) pos + component.count else -1
            is TimeComponent.UnixTimestamp -> parseUnixTimestamp(parsed, input, pos, component)
            is TimeComponent.End -> if (component.discardTrailing || pos == input.size) input.size else -1
        }

    private fun parseYear(
        parsed: Parsed,
        input: ByteArray,
        pos: Int,
        component: TimeComponent.Year,
    ): Int {
        if (component.repr == TimeComponent.YearRepr.LAST_TWO) {
            val num = padded(input, pos, 2, 2, component.padding) ?: return -1
            if (num.value > 99) return -1
            if (component.iso) parsed.isoYearLastTwo = num.value.toInt() else parsed.yearLastTwo = num.value.toInt()
            return num.end
        }
        val (sign, at) = sign(input, pos)
        if (sign == 0 && component.signMandatory) return -1
        if (component.repr == TimeComponent.YearRepr.FULL) {
            val num = padded(if (sign == 0) input else input, at, 4, 4, component.padding) ?: return -1
            val value = if (sign < 0) -num.value.toInt() else num.value.toInt()
            if (value !in -MAX_YEAR..MAX_YEAR) return -1
            if (component.iso) parsed.isoYear = value else parsed.year = value
            return num.end
        }
        // The century: two digits after a sign, or one or two without one.
        val num = (if (sign != 0) padded(input, at, 2, 2, component.padding) else padded(input, at, 1, 2, component.padding)) ?: return -1
        val value = if (sign < 0) -num.value.toInt() else num.value.toInt()
        if (value !in -99..99) return -1
        val negative = if (value != 0) value < 0 else sign < 0
        if (component.iso) {
            parsed.isoYearCentury = value
            parsed.isoYearCenturyNegative = negative
        } else {
            parsed.yearCentury = value
            parsed.yearCenturyNegative = negative
        }
        return num.end
    }

    private fun parseSubsecond(
        parsed: Parsed,
        input: ByteArray,
        pos: Int,
        digits: Int,
    ): Int {
        if (digits > 0) {
            var value = 0
            for (i in 0..<digits) {
                val d = digitAt(input, pos + i)
                if (d < 0) return -1
                value = value * 10 + d
            }
            for (i in digits..<9) value *= 10
            parsed.subsecond = value
            return pos + digits
        }
        var at = pos
        var value = digitAt(input, at).let { if (it < 0) return -1 else it } * 100_000_000
        at++
        var multiplier = 10_000_000
        while (multiplier > 0) {
            val d = digitAt(input, at)
            if (d < 0) break
            value += d * multiplier
            multiplier /= 10
            at++
        }
        // At most 32 digits in all; the digits after the ninth are read and dropped.
        if (multiplier == 0) {
            var extra = 0
            while (extra < 23 && digitAt(input, at) >= 0) {
                at++
                extra++
            }
        }
        parsed.subsecond = value
        return at
    }

    private val MIN_UNIX_NANOS: BigInteger = unixNanos(LocalDateTime.of(-MAX_YEAR, 1, 1, 0, 0))
    private val MAX_UNIX_NANOS: BigInteger = unixNanos(LocalDateTime.of(MAX_YEAR, 12, 31, 23, 59, 59, 999_999_999))

    private fun unixNanos(time: LocalDateTime): BigInteger =
        BigInteger.valueOf(time.toEpochSecond(ZoneOffset.UTC)).multiply(NANOS_PER_SECOND).add(BigInteger.valueOf(time.nano.toLong()))

    private fun parseUnixTimestamp(
        parsed: Parsed,
        input: ByteArray,
        pos: Int,
        component: TimeComponent.UnixTimestamp,
    ): Int {
        val (sign, at) = sign(input, pos)
        var end = at
        var value = BigInteger.ZERO
        while (end - at < component.maxDigits) {
            val d = digitAt(input, end)
            if (d < 0) break
            value = value.multiply(BigInteger.TEN).add(BigInteger.valueOf(d.toLong()))
            end++
        }
        if (end == at) return -1
        if (sign == 0 && component.signMandatory) return -1
        var nanos = value.multiply(BigInteger.valueOf(component.unit))
        if (sign < 0) nanos = nanos.negate()
        if (nanos < MIN_UNIX_NANOS || nanos > MAX_UNIX_NANOS) return -1
        parsed.unixTimestampNanos = nanos
        return end
    }

    /** `OffsetDateTime::try_from(parsed)`, falling back to the default offset when the text has none. */
    fun complete(
        parsed: Parsed,
        defaultOffset: Int,
    ): OffsetTime? {
        val unix = parsed.unixTimestampNanos
        if (unix != null) {
            val parts = unix.divideAndRemainder(NANOS_PER_SECOND)
            var seconds = parts[0].toLong()
            var nanos = parts[1].toInt()
            if (nanos < 0) {
                seconds -= 1
                nanos += 1_000_000_000
            }
            parsed.subsecond?.let { nanos = it }
            return OffsetTime(LocalDateTime.ofEpochSecond(seconds, nanos, ZoneOffset.UTC), 0)
        }
        return try {
            val date = date(parsed)
            val time = time(parsed)
            val offset =
                if (parsed.offsetHour == null) {
                    defaultOffset
                } else {
                    offset(parsed)
                }
            OffsetTime(LocalDateTime.of(date, time), offset)
        } catch (e: Insufficient) {
            null
        } catch (e: OutOfRange) {
            null
        }
    }

    private fun date(parsed: Parsed): LocalDate {
        var year = parsed.year
        if (year == null && parsed.yearCentury != null && parsed.yearLastTwo != null) {
            year = century(parsed.yearCentury!!, parsed.yearCenturyNegative, parsed.yearLastTwo!!)
        }
        var isoYear = parsed.isoYear
        if (isoYear == null && parsed.isoYearCentury != null && parsed.isoYearLastTwo != null) {
            isoYear = century(parsed.isoYearCentury!!, parsed.isoYearCenturyNegative, parsed.isoYearLastTwo!!)
        }
        val month = parsed.month
        val day = parsed.day
        val ordinal = parsed.ordinal
        val weekday = parsed.weekday
        return when {
            year != null && ordinal != null -> ordinalDate(year, ordinal)
            year != null && month != null && day != null -> calendarDate(year, month, day)
            isoYear != null && parsed.isoWeekNumber != null && weekday != null -> isoWeekDate(isoYear, parsed.isoWeekNumber!!, weekday)
            year != null && parsed.sundayWeekNumber != null && weekday != null ->
                ordinalDate(year, ((parsed.sundayWeekNumber!! * 7 + (weekday + 1) % 7 - adjustment(year) + 1) and 0xFFFF))
            year != null && parsed.mondayWeekNumber != null && weekday != null ->
                ordinalDate(year, ((parsed.mondayWeekNumber!! * 7 + weekday - adjustment(year) + 1) and 0xFFFF))
            else -> throw Insufficient()
        }
    }

    private fun century(
        century: Int,
        negative: Boolean,
        lastTwo: Int,
    ): Int = if (negative) 100 * century - lastTwo else 100 * century + lastTwo

    /** The weekday of January 1 as the `time` crate counts it for week numbers. */
    private fun adjustment(year: Int): Int =
        when (LocalDate.of(year, 1, 1).dayOfWeek) {
            DayOfWeek.MONDAY -> 7
            DayOfWeek.TUESDAY -> 1
            DayOfWeek.WEDNESDAY -> 2
            DayOfWeek.THURSDAY -> 3
            DayOfWeek.FRIDAY -> 4
            DayOfWeek.SATURDAY -> 5
            else -> 6
        }

    private fun ordinalDate(
        year: Int,
        ordinal: Int,
    ): LocalDate {
        if (year !in -MAX_YEAR..MAX_YEAR || ordinal !in 1..(if (java.time.Year.isLeap(year.toLong())) 366 else 365)) throw OutOfRange()
        return LocalDate.ofYearDay(year, ordinal)
    }

    private fun calendarDate(
        year: Int,
        month: Int,
        day: Int,
    ): LocalDate {
        if (year !in -MAX_YEAR..MAX_YEAR || month !in 1..12) throw OutOfRange()
        if (day !in 1..java.time.YearMonth.of(year, month).lengthOfMonth()) throw OutOfRange()
        return LocalDate.of(year, month, day)
    }

    private fun isoWeekDate(
        isoYear: Int,
        week: Int,
        weekday: Int,
    ): LocalDate {
        if (isoYear !in -MAX_YEAR..MAX_YEAR) throw OutOfRange()
        val base = LocalDate.of(isoYear, 1, 4)
        val weeks = base.range(IsoFields.WEEK_OF_WEEK_BASED_YEAR).maximum
        if (week !in 1..weeks) throw OutOfRange()
        val date = base.with(IsoFields.WEEK_OF_WEEK_BASED_YEAR, week.toLong()).with(DayOfWeek.of(weekday + 1))
        if (date.year !in -MAX_YEAR..MAX_YEAR) throw OutOfRange()
        return date
    }

    private fun time(parsed: Parsed): java.time.LocalTime {
        val hour12 = parsed.hour12
        val pm = parsed.hour12IsPm
        val hour =
            when {
                parsed.hour24 != null -> parsed.hour24!!
                hour12 != null && pm == false && hour12 == 12 -> 0
                hour12 != null && pm == true && hour12 == 12 -> 12
                hour12 != null && pm == false -> hour12
                hour12 != null && pm == true -> hour12 + 12
                else -> throw Insufficient()
            }
        val minute = parsed.minute
        val second = parsed.second
        val subsecond = parsed.subsecond
        if (parsed.hour24 == null && hour12 != null && pm != null && minute == null && second == null && subsecond == null) {
            return localTime(hour, 0, 0, 0)
        }
        return when {
            minute == null && second == null && subsecond == null -> localTime(hour, 0, 0, 0)
            minute != null && second == null && subsecond == null -> localTime(hour, minute, 0, 0)
            minute != null && second != null && subsecond == null -> localTime(hour, minute, second, 0)
            minute != null && second != null && subsecond != null -> localTime(hour, minute, second, subsecond)
            else -> throw Insufficient()
        }
    }

    private fun localTime(
        hour: Int,
        minute: Int,
        second: Int,
        nano: Int,
    ): java.time.LocalTime {
        if (hour !in 0..23 || minute !in 0..59 || second !in 0..59) throw OutOfRange()
        return java.time.LocalTime.of(hour, minute, second, nano)
    }

    /** `UtcOffset::try_from(parsed)` in whole seconds. */
    fun offset(parsed: Parsed): Int {
        val hour = parsed.offsetHour ?: throw Insufficient()
        val minute = parsed.offsetMinuteSigned()
        val second = if (minute != null) parsed.offsetSecondSigned() else null
        val m = minute ?: 0
        val s = second ?: 0
        if (hour !in -25..25 || m !in -59..59 || s !in -59..59) throw OutOfRange()
        return hour * 3600 + m * 60 + s
    }
}
