package io.github.charminggroot.moldette.spec

import com.fasterxml.jackson.core.io.NumberOutput
import io.github.charminggroot.moldette.core.Timestamp
import java.math.BigDecimal
import java.net.Inet4Address
import java.net.InetAddress
import java.time.LocalDateTime
import java.time.ZoneOffset

/**
 * A finite float as serde_json writes it with ryu: the shortest digits that
 * read back as the same number, in plain notation from 1e-5 up to below 1e16
 * and in scientific notation otherwise, with a sign on the exponent (`1e+16`).
 */
internal fun formatFloat(number: Double): String {
    if (number == 0.0) return if (1.0 / number < 0) "-0.0" else "0.0"
    val magnitude = Math.abs(number)
    // The Schubfach writer of jackson-core gives the shortest digits on any
    // JDK; `Double.toString` does only from JDK 19.
    var (digits, point) = decimal(NumberOutput.toString(magnitude, true))
    if (digits.length == 2) {
        // Java writes two digits where one digit also reads back; ryu writes one.
        oneDigit(magnitude, digits, point)?.let {
            digits = it.first
            point = it.second
        }
    }
    val out = StringBuilder(24)
    if (number < 0) out.append('-')
    val length = digits.length
    when {
        point >= length && point <= 16 -> {
            out.append(digits)
            repeat(point - length) { out.append('0') }
            out.append(".0")
        }
        point in 1..16 -> out.append(digits, 0, point).append('.').append(digits, point, length)
        point in -4..0 -> {
            out.append("0.")
            repeat(-point) { out.append('0') }
            out.append(digits)
        }
        else -> {
            out.append(digits[0])
            if (length > 1) out.append('.').append(digits, 1, length)
            out.append('e')
            if (point > 0) out.append('+')
            out.append(point - 1)
        }
    }
    return out.toString()
}

/**
 * The significant digits of a positive number written by Java, and the
 * position of the decimal point among them: the number is `0.digits × 10^point`.
 */
private fun decimal(text: String): Pair<String, Int> {
    val e = text.indexOf('E')
    val mantissa = if (e < 0) text else text.substring(0, e)
    val exponent = if (e < 0) 0 else text.substring(e + 1).toInt()
    val dot = mantissa.indexOf('.')
    val whole = if (dot < 0) mantissa else mantissa.substring(0, dot) + mantissa.substring(dot + 1)
    var point = (if (dot < 0) mantissa.length else dot) + exponent
    var start = 0
    while (whole[start] == '0') {
        start++
        point--
    }
    return whole.substring(start).trimEnd('0') to point
}

private fun oneDigit(
    magnitude: Double,
    digits: String,
    point: Int,
): Pair<String, Int>? {
    val first = digits[0] - '0'
    val candidates =
        listOf(first to point, (first + 1) to point)
            .map { (digit, at) -> if (digit == 10) "1" to at + 1 else digit.toString() to at }
            .filter { (digit, at) -> "${digit}e${at - 1}".toDouble() == magnitude }
    if (candidates.size < 2) return candidates.firstOrNull()
    val exact = BigDecimal(magnitude)
    val (low, high) = candidates.map { (digit, at) -> BigDecimal(digit).scaleByPowerOfTen(at - 1) }
    val order = exact.subtract(low).compareTo(high.subtract(exact))
    return when {
        order < 0 -> candidates[0]
        order > 0 -> candidates[1]
        else -> candidates.first { (it.first[0] - '0') % 2 == 0 }
    }
}

// The range `OffsetDateTime::from_unix_timestamp` of the `time` crate
// accepts without `large-dates`: -9999-01-01T00:00:00Z to 9999-12-31T23:59:59Z.
private const val MIN_SECONDS = -377_705_116_800L
private const val MAX_SECONDS = 253_402_300_799L

/** RFC 3339 as `moldette-spec` writes it, or `null` when RFC 3339 cannot represent the timestamp. */
internal fun rfc3339(timestamp: Timestamp): String? {
    val offset = timestamp.offsetSeconds
    if (offset % 60 != 0 || Math.abs(offset) / 3600 > 23) return null
    if (timestamp.seconds !in MIN_SECONDS..MAX_SECONDS) return null
    val local = LocalDateTime.ofEpochSecond(timestamp.seconds + offset, timestamp.nanos, ZoneOffset.UTC)
    if (local.year !in 0..9999) return null
    val out = StringBuilder(35)
    pad(out, local.year, 4).append('-')
    pad(out, local.monthValue, 2).append('-')
    pad(out, local.dayOfMonth, 2).append('T')
    pad(out, local.hour, 2).append(':')
    pad(out, local.minute, 2).append(':')
    pad(out, local.second, 2)
    if (local.nano != 0) {
        var nanos = local.nano
        var width = 9
        while (nanos % 10 == 0) {
            nanos /= 10
            width--
        }
        pad(out.append('.'), nanos, width)
    }
    if (offset == 0) return out.append('Z').toString()
    val abs = Math.abs(offset)
    out.append(if (offset < 0) '-' else '+')
    pad(out, abs / 3600, 2).append(':')
    return pad(out, abs / 60 % 60, 2).toString()
}

private fun pad(
    out: StringBuilder,
    value: Int,
    width: Int,
): StringBuilder {
    val text = value.toString()
    repeat(width - text.length) { out.append('0') }
    return out.append(text)
}

/**
 * An address as Rust writes it: IPv6 with the first longest run of two or more
 * zero groups as `::`, and IPv4-mapped addresses as `::ffff:a.b.c.d`. A scope,
 * which Rust addresses do not have, is not written.
 */
internal fun ipText(address: InetAddress): String {
    val bytes = address.address
    if (address is Inet4Address) return dotted(bytes, 0)
    val groups = IntArray(8) { (bytes[2 * it].toInt() and 0xFF shl 8) or (bytes[2 * it + 1].toInt() and 0xFF) }
    if ((0..4).all { groups[it] == 0 } && groups[5] == 0xFFFF) return "::ffff:" + dotted(bytes, 12)
    var runStart = 0
    var runLength = 0
    var start = 0
    var length = 0
    for (i in 0..7) {
        if (groups[i] == 0) {
            if (length == 0) start = i
            length++
            if (length > runLength) {
                runStart = start
                runLength = length
            }
        } else {
            length = 0
        }
    }
    val out = StringBuilder(39)
    if (runLength > 1) {
        hexGroups(out, groups, 0, runStart)
        out.append("::")
        hexGroups(out, groups, runStart + runLength, 8)
    } else {
        hexGroups(out, groups, 0, 8)
    }
    return out.toString()
}

private fun hexGroups(
    out: StringBuilder,
    groups: IntArray,
    from: Int,
    to: Int,
) {
    for (i in from..<to) {
        if (i > from) out.append(':')
        out.append(Integer.toHexString(groups[i]))
    }
}

private fun dotted(
    bytes: ByteArray,
    from: Int,
): String = (from..<from + 4).joinToString(".") { (bytes[it].toInt() and 0xFF).toString() }
