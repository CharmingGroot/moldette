package io.github.charminggroot.moldette.core

import java.time.DateTimeException
import java.time.LocalDate
import java.time.LocalDateTime
import java.time.LocalTime
import java.time.ZoneOffset

/** RFC 3339 as `OffsetDateTime::parse(text, &Rfc3339)` of the `time` crate reads it. */
internal object Rfc3339 {
    fun parse(text: String): Timestamp? {
        val reader = Reader(text)
        val year = reader.digits(4) ?: return null
        if (!reader.char('-')) return null
        val month = reader.digits(2)?.takeIf { it != 0 } ?: return null
        if (!reader.char('-')) return null
        val day = reader.digits(2) ?: return null
        // Any one byte separates the date from the time.
        if (!reader.asciiByte()) return null
        val hour = reader.digits(2) ?: return null
        if (!reader.char(':')) return null
        val minute = reader.digits(2) ?: return null
        if (!reader.char(':')) return null
        var second = reader.digits(2) ?: return null
        var nanos = 0
        if (reader.char('.')) {
            var multiplier = 100_000_000
            nanos = (reader.digit() ?: return null) * multiplier
            while (true) {
                val digit = reader.digit() ?: break
                multiplier /= 10
                nanos += digit * multiplier
            }
        }
        val offsetSeconds: Int
        if (reader.char('Z') || reader.char('z')) {
            offsetSeconds = 0
        } else {
            val sign =
                when {
                    reader.char('+') -> 1
                    reader.char('-') -> -1
                    else -> return null
                }
            val offsetHour = reader.digits(2)?.takeIf { it <= 23 } ?: return null
            if (!reader.char(':')) return null
            val offsetMinute = reader.digits(2)?.takeIf { it <= 59 } ?: return null
            offsetSeconds = sign * (offsetHour * 3600 + offsetMinute * 60)
        }
        if (!reader.atEnd()) return null
        val leapSecond = second == 60
        if (leapSecond) {
            second = 59
            nanos = 999_999_999
        }
        if (month > 12 || hour > 23 || minute > 59 || second > 59) return null
        val local =
            try {
                LocalDateTime.of(LocalDate.of(year, month, day), LocalTime.of(hour, minute, second, nanos))
            } catch (e: DateTimeException) {
                return null
            }
        // `ZoneOffset` stops at 18 hours; RFC 3339 offsets reach 23:59.
        val seconds = local.toEpochSecond(ZoneOffset.UTC) - offsetSeconds
        if (leapSecond) {
            val utc = LocalDateTime.ofEpochSecond(seconds, nanos, ZoneOffset.UTC)
            val lastDay = utc.toLocalDate().lengthOfMonth()
            if (utc.hour != 23 || utc.minute != 59 || utc.second != 59 || utc.dayOfMonth != lastDay) return null
        }
        return Timestamp.of(seconds, nanos, offsetSeconds)
    }

    private class Reader(
        private val text: String,
    ) {
        private var pos = 0

        fun atEnd(): Boolean = pos == text.length

        fun char(c: Char): Boolean {
            if (pos < text.length && text[pos] == c) {
                pos++
                return true
            }
            return false
        }

        fun asciiByte(): Boolean {
            if (pos < text.length && text[pos].code < 0x80) {
                pos++
                return true
            }
            return false
        }

        fun digit(): Int? {
            if (pos < text.length && text[pos] in '0'..'9') return text[pos++] - '0'
            return null
        }

        fun digits(count: Int): Int? {
            var value = 0
            for (i in 0..<count) {
                if (pos + i >= text.length || text[pos + i] !in '0'..'9') return null
                value = value * 10 + (text[pos + i] - '0')
            }
            pos += count
            return value
        }
    }
}
