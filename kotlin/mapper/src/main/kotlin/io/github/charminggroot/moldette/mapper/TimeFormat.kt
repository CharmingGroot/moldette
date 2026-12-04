package io.github.charminggroot.moldette.mapper

// A port of `time::format_description::parse_owned::<2>` (time 0.3.55,
// without the `large-dates` feature): the version 2 format description
// syntax, read over the UTF-8 bytes of the description.

internal class FormatException : Exception()

internal enum class Padding { SPACE, ZERO, NONE }

internal sealed interface TimeComponent {
    data class Day(val padding: Padding) : TimeComponent

    data class MonthNumerical(val padding: Padding) : TimeComponent

    data class MonthName(val long: Boolean, val caseSensitive: Boolean) : TimeComponent

    data class Ordinal(val padding: Padding) : TimeComponent

    data class WeekdayName(val long: Boolean, val caseSensitive: Boolean) : TimeComponent

    /** A weekday as a number from Sunday or from Monday. */
    data class WeekdayNumber(val fromSunday: Boolean, val oneIndexed: Boolean) : TimeComponent

    enum class WeekRepr { ISO, SUNDAY, MONDAY }

    data class WeekNumber(val padding: Padding, val repr: WeekRepr) : TimeComponent

    enum class YearRepr { FULL, CENTURY, LAST_TWO }

    data class Year(val padding: Padding, val repr: YearRepr, val iso: Boolean, val signMandatory: Boolean) : TimeComponent

    data class Hour(val padding: Padding, val twelve: Boolean) : TimeComponent

    data class Minute(val padding: Padding) : TimeComponent

    data class Period(val upper: Boolean, val caseSensitive: Boolean) : TimeComponent

    data class Second(val padding: Padding) : TimeComponent

    /** `digits` from 1 to 9, or 0 for `1+`. */
    data class Subsecond(val digits: Int) : TimeComponent

    data class OffsetHour(val padding: Padding, val signMandatory: Boolean) : TimeComponent

    data class OffsetMinute(val padding: Padding) : TimeComponent

    data class OffsetSecond(val padding: Padding) : TimeComponent

    data class Ignore(val count: Int) : TimeComponent

    /** `unit` is the number of nanoseconds of one digit: 10^9, 10^6, 10^3 or 1. */
    data class UnixTimestamp(val unit: Long, val maxDigits: Int, val signMandatory: Boolean) : TimeComponent

    data class End(val discardTrailing: Boolean) : TimeComponent
}

internal sealed interface FormatItem {
    class Literal(val bytes: ByteArray) : FormatItem

    class Component(val component: TimeComponent) : FormatItem

    class Compound(val items: List<FormatItem>) : FormatItem

    class Optional(val item: FormatItem) : FormatItem

    class First(val items: List<FormatItem>) : FormatItem
}

private fun itemsToItem(items: List<FormatItem>): FormatItem = items.singleOrNull() ?: FormatItem.Compound(items)

/** Parses a version 2 format description, or throws [FormatException]. */
internal fun parseTimeFormat(description: String): FormatItem {
    val lexer = TimeFormatLexer(description.toByteArray(Charsets.UTF_8))
    val items = ArrayList<FormatItem>()
    while (!lexer.atEnd()) items.add(lexer.parseNextItem())
    return itemsToItem(items)
}

private class Modifier(
    val key: String,
    val value: String,
)

private class Nested(
    var leadingWhitespace: Boolean,
    val items: List<FormatItem>,
)

private class TimeFormatLexer(
    private val input: ByteArray,
) {
    private var pos = 0
    private var depth = 0

    fun atEnd(): Boolean = pos == input.size

    private fun fail(): Nothing = throw FormatException()

    private fun peek(offset: Int = 0): Int? = if (pos + offset < input.size) input[pos + offset].toInt() and 0xFF else null

    private fun isLiteralContext(): Boolean = depth % 2 == 0

    /** `u8::is_ascii_whitespace`: space, tab, line feed, form feed and carriage return. */
    private fun isWhitespace(b: Int): Boolean = b == 0x20 || b == 0x09 || b == 0x0A || b == 0x0C || b == 0x0D

    private fun consumeWhitespace(): Boolean {
        val start = pos
        while (pos < input.size && isWhitespace(input[pos].toInt() and 0xFF)) pos++
        return pos > start
    }

    private fun consumeComponentPart(): String? {
        val start = pos
        while (pos < input.size) {
            val b = input[pos].toInt() and 0xFF
            if (isWhitespace(b) || b == '\\'.code || b == '['.code || b == ']'.code) break
            pos++
        }
        return if (pos == start) null else String(input, start, pos - start, Charsets.UTF_8)
    }

    private fun consumeClosingBracket(): Boolean {
        if (peek() != ']'.code) return false
        depth--
        pos++
        return true
    }

    fun parseNextItem(): FormatItem =
        when (peek()) {
            '['.code -> consumeComponent()
            ']'.code -> {
                pos++
                FormatItem.Literal(byteArrayOf(']'.code.toByte()))
            }
            '\\'.code -> FormatItem.Literal(consumeBackslashEscape())
            else -> FormatItem.Literal(consumeLiteral())
        }

    private fun consumeLiteral(): ByteArray {
        val start = pos
        while (pos < input.size) {
            val b = input[pos].toInt() and 0xFF
            if (b == '['.code || b == ']'.code || b == '\\'.code) break
            pos++
        }
        return input.copyOfRange(start, pos)
    }

    private fun consumeBackslashEscape(): ByteArray {
        val next = peek(1) ?: fail()
        if (next != '\\'.code && next != '['.code && next != ']'.code) fail()
        pos += 2
        return byteArrayOf(next.toByte())
    }

    private fun consumeComponent(): FormatItem {
        if (depth + 1 > 255) fail()
        depth++
        pos++
        consumeWhitespace()
        val name = consumeComponentPart() ?: fail()
        val (modifiers, trailingWhitespace) = parseModifiers()
        val nested = ArrayList<Nested>()
        while (isNestedDescriptionStart()) {
            val description =
                try {
                    consumeNested()
                } catch (e: FormatException) {
                    break
                }
            nested.add(description)
        }
        if (trailingWhitespace && nested.isNotEmpty()) nested[0].leadingWhitespace = true
        if (!trailingWhitespace || nested.isNotEmpty()) consumeWhitespace()
        if (!consumeClosingBracket()) fail()
        if (nested.isNotEmpty() && !nested[0].leadingWhitespace) fail()
        if (identEq(name, "optional")) {
            var format = true
            for (modifier in modifiers) {
                if (!identEq(modifier.key, "format")) fail()
                format =
                    when {
                        identEq(modifier.value, "true") -> true
                        identEq(modifier.value, "false") -> false
                        else -> fail()
                    }
            }
            val single = nested.singleOrNull() ?: fail()
            if (!format) fail()
            return FormatItem.Optional(itemsToItem(single.items))
        }
        if (identEq(name, "first")) {
            if (modifiers.isNotEmpty()) fail()
            return FormatItem.First(nested.map { itemsToItem(it.items) })
        }
        if (nested.isNotEmpty()) fail()
        return FormatItem.Component(component(name, modifiers))
    }

    /** Returns the modifiers and whether whitespace followed the last one. */
    private fun parseModifiers(): Pair<List<Modifier>, Boolean> {
        val modifiers = ArrayList<Modifier>()
        while (true) {
            if (!consumeWhitespace()) return modifiers to false
            val token = consumeComponentPart() ?: return modifiers to true
            val colon = token.indexOf(':')
            if (colon <= 0 || colon == token.length - 1) fail()
            modifiers.add(Modifier(token.substring(0, colon), token.substring(colon + 1)))
        }
    }

    private fun isNestedDescriptionStart(): Boolean {
        var i = pos
        while (i < input.size && isWhitespace(input[i].toInt() and 0xFF)) i++
        return i < input.size && input[i] == '['.code.toByte()
    }

    private fun consumeNested(): Nested {
        val leading = consumeWhitespace()
        if (depth + 1 > 255) fail()
        depth++
        pos++
        val items = ArrayList<FormatItem>()
        while (!atEnd()) {
            if (isLiteralContext() && peek() == ']'.code) break
            items.add(parseNextItem())
        }
        if (!consumeClosingBracket()) {
            depth--
            fail()
        }
        return Nested(leading, items)
    }

    private fun component(
        name: String,
        modifiers: List<Modifier>,
    ): TimeComponent {
        val values = HashMap<String, String>()
        val padding = "padding" to listOf("space", "zero", "none")
        val caseSensitive = "case_sensitive" to listOf("true", "false")
        val sign = "sign" to listOf("automatic", "mandatory")
        // The values each modifier of the component takes; `null` for the count of `ignore`.
        val allowed: Map<String, List<String>?> =
            when {
                identEq(name, "day") -> mapOf(padding)
                identEq(name, "end") -> mapOf("trailing_input" to listOf("prohibit", "discard"))
                identEq(name, "hour") -> mapOf(padding, "repr" to listOf("12", "24"))
                identEq(name, "ignore") -> mapOf("count" to null)
                identEq(name, "minute") -> mapOf(padding)
                identEq(name, "month") -> mapOf(padding, "repr" to listOf("numerical", "long", "short"), caseSensitive)
                identEq(name, "offset_hour") -> mapOf(sign, padding)
                identEq(name, "offset_minute") -> mapOf(padding)
                identEq(name, "offset_second") -> mapOf(padding)
                identEq(name, "ordinal") -> mapOf(padding)
                identEq(name, "period") -> mapOf("case" to listOf("lower", "upper"), caseSensitive)
                identEq(name, "second") -> mapOf(padding)
                identEq(name, "subsecond") -> mapOf("digits" to listOf("1", "2", "3", "4", "5", "6", "7", "8", "9", "1+"))
                identEq(name, "unix_timestamp") ->
                    mapOf("precision" to listOf("second", "millisecond", "microsecond", "nanosecond"), sign)
                identEq(name, "weekday") ->
                    mapOf("repr" to listOf("short", "long", "sunday", "monday"), "one_indexed" to listOf("true", "false"), caseSensitive)
                identEq(name, "week_number") -> mapOf(padding, "repr" to listOf("iso", "sunday", "monday"))
                identEq(name, "year") ->
                    mapOf(
                        padding,
                        "repr" to listOf("full", "century", "last_two"),
                        "range" to listOf("standard", "extended"),
                        "base" to listOf("calendar", "iso_week"),
                        sign,
                    )
                else -> fail()
            }
        // In version 2 a repeated key is allowed: each value is checked, and the last is kept.
        for (modifier in modifiers) {
            val key = allowed.keys.find { identEq(modifier.key, it) } ?: fail()
            val options = allowed.getValue(key)
            val value =
                if (options == null) {
                    parseNonZeroU16(modifier.value)?.toString() ?: fail()
                } else {
                    options.find { identEq(modifier.value, it) } ?: fail()
                }
            values[key] = value
        }

        fun choice(
            key: String,
            default: String,
            @Suppress("UNUSED_PARAMETER") vararg options: String,
        ): String = values[key] ?: default

        fun pad(): Padding =
            when (choice("padding", "zero", "space", "zero", "none")) {
                "space" -> Padding.SPACE
                "none" -> Padding.NONE
                else -> Padding.ZERO
            }

        fun flag(
            key: String,
            default: Boolean,
            whenTrue: String,
            whenFalse: String,
        ): Boolean = choice(key, if (default) whenTrue else whenFalse, whenTrue, whenFalse) == whenTrue

        // Each modifier value is checked even when the representation ignores it.
        return when {
            identEq(name, "day") -> TimeComponent.Day(pad())
            identEq(name, "end") ->
                TimeComponent.End(choice("trailing_input", "prohibit", "prohibit", "discard") == "discard")
            identEq(name, "hour") -> {
                val p = pad()
                TimeComponent.Hour(p, choice("repr", "24", "12", "24") == "12")
            }
            identEq(name, "ignore") -> TimeComponent.Ignore((values["count"] ?: fail()).toInt())
            identEq(name, "minute") -> TimeComponent.Minute(pad())
            identEq(name, "month") -> {
                val p = pad()
                val repr = choice("repr", "numerical", "numerical", "long", "short")
                val caseSensitive = flag("case_sensitive", true, "true", "false")
                when (repr) {
                    "numerical" -> TimeComponent.MonthNumerical(p)
                    else -> TimeComponent.MonthName(repr == "long", caseSensitive)
                }
            }
            identEq(name, "offset_hour") -> {
                val sign = flag("sign", false, "mandatory", "automatic")
                TimeComponent.OffsetHour(pad(), sign)
            }
            identEq(name, "offset_minute") -> TimeComponent.OffsetMinute(pad())
            identEq(name, "offset_second") -> TimeComponent.OffsetSecond(pad())
            identEq(name, "ordinal") -> TimeComponent.Ordinal(pad())
            identEq(name, "period") -> {
                val upper = flag("case", true, "upper", "lower")
                TimeComponent.Period(upper, flag("case_sensitive", true, "true", "false"))
            }
            identEq(name, "second") -> TimeComponent.Second(pad())
            identEq(name, "subsecond") -> {
                val digits = choice("digits", "1+", "1", "2", "3", "4", "5", "6", "7", "8", "9", "1+")
                TimeComponent.Subsecond(if (digits == "1+") 0 else digits.toInt())
            }
            identEq(name, "unix_timestamp") -> {
                val precision = choice("precision", "second", "second", "millisecond", "microsecond", "nanosecond")
                val sign = flag("sign", false, "mandatory", "automatic")
                when (precision) {
                    "millisecond" -> TimeComponent.UnixTimestamp(1_000_000, 17, sign)
                    "microsecond" -> TimeComponent.UnixTimestamp(1_000, 20, sign)
                    "nanosecond" -> TimeComponent.UnixTimestamp(1, 23, sign)
                    else -> TimeComponent.UnixTimestamp(1_000_000_000, 14, sign)
                }
            }
            identEq(name, "weekday") -> {
                val repr = choice("repr", "long", "short", "long", "sunday", "monday")
                val oneIndexed = flag("one_indexed", true, "true", "false")
                val caseSensitive = flag("case_sensitive", true, "true", "false")
                when (repr) {
                    "short" -> TimeComponent.WeekdayName(false, caseSensitive)
                    "long" -> TimeComponent.WeekdayName(true, caseSensitive)
                    else -> TimeComponent.WeekdayNumber(repr == "sunday", oneIndexed)
                }
            }
            identEq(name, "week_number") -> {
                val p = pad()
                val repr =
                    when (choice("repr", "iso", "iso", "sunday", "monday")) {
                        "sunday" -> TimeComponent.WeekRepr.SUNDAY
                        "monday" -> TimeComponent.WeekRepr.MONDAY
                        else -> TimeComponent.WeekRepr.ISO
                    }
                TimeComponent.WeekNumber(p, repr)
            }
            else -> {
                val p = pad()
                val repr =
                    when (choice("repr", "full", "full", "century", "last_two")) {
                        "century" -> TimeComponent.YearRepr.CENTURY
                        "last_two" -> TimeComponent.YearRepr.LAST_TWO
                        else -> TimeComponent.YearRepr.FULL
                    }
                // Read for validity only: without `large-dates` every range is the standard one.
                choice("range", "extended", "standard", "extended")
                val iso = choice("base", "calendar", "calendar", "iso_week") == "iso_week"
                val sign = flag("sign", false, "mandatory", "automatic")
                TimeComponent.Year(p, repr, iso, sign)
            }
        }
    }

    /** `ident_eq` of version 2: `provided`, lowercased in ASCII, equals `expected`. */
    private fun identEq(
        provided: String,
        expected: String,
    ): Boolean {
        val bytes = provided.toByteArray(Charsets.UTF_8)
        if (bytes.size != expected.length) return false
        for (i in bytes.indices) {
            var b = bytes[i].toInt() and 0xFF
            if (b in 'A'.code..'Z'.code) b += 32
            if (b != expected[i].code) return false
        }
        return true
    }

    /** `NonZero<u16>::from_str`: an optional `+` and decimal digits, from 1 to 65535. */
    private fun parseNonZeroU16(text: String): Int? {
        val digits = text.removePrefix("+")
        if (digits.isEmpty() || !digits.all { it in '0'..'9' }) return null
        val value = digits.toBigInteger()
        return if (value.signum() > 0 && value <= 65535.toBigInteger()) value.toInt() else null
    }
}
