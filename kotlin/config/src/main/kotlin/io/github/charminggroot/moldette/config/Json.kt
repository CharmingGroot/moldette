package io.github.charminggroot.moldette.config

import com.fasterxml.jackson.core.JacksonException
import com.fasterxml.jackson.core.JsonFactory
import com.fasterxml.jackson.core.JsonLocation
import com.fasterxml.jackson.core.JsonParser
import com.fasterxml.jackson.core.JsonToken
import com.fasterxml.jackson.core.StreamReadConstraints
import com.fasterxml.jackson.core.io.NumberOutput
import java.math.BigDecimal
import java.math.BigInteger

// As serde_json reads it: 127 levels, and Rust `{:?}` text for other numbers; see #158.

private val FACTORY: JsonFactory =
    JsonFactory
        .builder()
        .streamReadConstraints(
            StreamReadConstraints
                .builder()
                .maxNestingDepth(127)
                .maxNumberLength(Int.MAX_VALUE)
                .maxStringLength(Int.MAX_VALUE)
                .maxNameLength(Int.MAX_VALUE)
                .build(),
        ).build()

private val I64_MAGNITUDE = BigInteger.ONE.shiftLeft(63)
private val U64_MAX = BigInteger.ONE.shiftLeft(64).subtract(BigInteger.ONE)

internal fun readJson(text: String): Node =
    try {
        FACTORY.createParser(text).use { parser ->
            val token = parser.nextToken() ?: throw syntax("EOF while parsing a value", parser.currentLocation())
            val node = value(parser, token)
            if (parser.nextToken() != null) throw syntax("trailing characters", parser.currentTokenLocation())
            node
        }
    } catch (err: JacksonException) {
        throw syntax(err.originalMessage, err.location)
    }

private fun syntax(
    message: String,
    location: JsonLocation?,
): LoadException {
    val position = location?.takeIf { it.lineNr > 0 }?.let { Position(it.lineNr, it.columnNr) }
    return LoadException(LoadErrorKind.Syntax(message), "", position)
}

private fun node(value: NodeValue): Node = Node(value, null)

private fun value(
    parser: JsonParser,
    token: JsonToken,
): Node =
    when (token) {
        JsonToken.START_OBJECT -> {
            val entries = ArrayList<Entry>()
            while (parser.nextToken() == JsonToken.FIELD_NAME) {
                val key = text(parser, parser.currentName())
                entries.add(Entry(Key(key, null), value(parser, parser.nextToken())))
            }
            node(NodeValue.Map(entries))
        }
        JsonToken.START_ARRAY -> {
            val items = ArrayList<Node>()
            while (true) {
                val item = parser.nextToken()
                if (item == JsonToken.END_ARRAY) break
                items.add(value(parser, item))
            }
            node(NodeValue.Sequence(items))
        }
        JsonToken.VALUE_STRING -> node(NodeValue.Text(text(parser, parser.text)))
        JsonToken.VALUE_NUMBER_INT -> node(NodeValue.Number(integer(parser)))
        JsonToken.VALUE_NUMBER_FLOAT -> node(NodeValue.Number(float(parser, parser.text.toDouble())))
        JsonToken.VALUE_TRUE -> node(NodeValue.Bool(true))
        JsonToken.VALUE_FALSE -> node(NodeValue.Bool(false))
        else -> node(NodeValue.Null)
    }

private fun text(
    parser: JsonParser,
    text: String,
): String {
    if (hasLoneSurrogate(text)) throw syntax("lone surrogate in hex escape", parser.currentTokenLocation())
    return text
}

private fun integer(parser: JsonParser): String {
    val text = parser.text
    val negative = text.startsWith('-')
    val magnitude = BigInteger(if (negative) text.substring(1) else text)
    return when {
        negative && magnitude.signum() == 0 -> "-0.0"
        negative && magnitude <= I64_MAGNITUDE -> "-$magnitude"
        negative -> float(parser, -magnitude.toDouble())
        magnitude <= U64_MAX -> magnitude.toString()
        else -> float(parser, magnitude.toDouble())
    }
}

private fun float(
    parser: JsonParser,
    number: Double,
): String {
    if (number.isInfinite()) throw syntax("number out of range", parser.currentTokenLocation())
    return debugFloat(number)
}

private fun hasLoneSurrogate(text: String): Boolean {
    var i = 0
    while (i < text.length) {
        val c = text[i]
        if (Character.isHighSurrogate(c) && i + 1 < text.length && Character.isLowSurrogate(text[i + 1])) {
            i += 2
            continue
        }
        if (Character.isSurrogate(c)) return true
        i++
    }
    return false
}

internal fun debugFloat(number: Double): String {
    if (number == 0.0) return if (1.0 / number < 0) "-0.0" else "0.0"
    val magnitude = Math.abs(number)
    var (digits, point) = decimal(NumberOutput.toString(magnitude, true))
    // Java writes two digits where one also reads back; Rust writes one; see #158.
    if (digits.length == 2) {
        oneDigit(magnitude, digits, point)?.let {
            digits = it.first
            point = it.second
        }
    }
    val out = StringBuilder(24)
    if (number < 0) out.append('-')
    val length = digits.length
    when {
        magnitude < 1e-4 || magnitude >= 1e16 -> {
            out.append(digits[0])
            if (length > 1) out.append('.').append(digits, 1, length)
            out.append('e').append(point - 1)
        }
        point <= 0 -> {
            out.append("0.")
            repeat(-point) { out.append('0') }
            out.append(digits)
        }
        point >= length -> {
            out.append(digits)
            repeat(point - length) { out.append('0') }
            out.append(".0")
        }
        else -> out.append(digits, 0, point).append('.').append(digits, point, length)
    }
    return out.toString()
}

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
