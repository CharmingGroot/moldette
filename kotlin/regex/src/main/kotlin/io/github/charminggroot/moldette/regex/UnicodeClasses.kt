package io.github.charminggroot.moldette.regex

// A port of the class lookup of `regex_syntax::unicode`.

internal class UnicodeClassException(
    message: String,
) : Exception(message)

private val AGES =
    listOf(
        "V1_1", "V2_0", "V2_1", "V3_0", "V3_1", "V3_2", "V4_0", "V4_1", "V5_0", "V5_1", "V5_2",
        "V6_0", "V6_1", "V6_2", "V6_3", "V7_0", "V8_0", "V9_0", "V10_0", "V11_0", "V12_0", "V12_1",
        "V13_0", "V14_0", "V15_0", "V15_1", "V16_0",
    )

internal object UnicodeClasses {
    fun perlDigit(): CharSet = table("perl:digit")

    fun perlSpace(): CharSet = table("perl:space")

    fun perlWord(): CharSet = table("perl:word")

    fun resolve(query: UnicodeQuery): CharSet =
        when (query) {
            is UnicodeQuery.OneLetter -> binary(String(Character.toChars(query.c)))
            is UnicodeQuery.Named -> binary(query.name)
            is UnicodeQuery.NamedValue -> byValue(query.name, query.value)
        }

    private fun binary(name: String): CharSet {
        val norm = normalize(name)
        if (norm != "cf" && norm != "sc" && norm != "lc") {
            canonicalProperty(norm)?.let { return boolProperty(it) }
        }
        canonicalGeneralCategory(norm)?.let { return generalCategory(it) }
        canonicalValue("Script", norm)?.let { return script(it) }
        throw UnicodeClassException("Unicode property not found")
    }

    private fun byValue(
        name: String,
        value: String,
    ): CharSet {
        val property = canonicalProperty(normalize(name)) ?: throw UnicodeClassException("Unicode property not found")
        val normValue = normalize(value)
        return when (property) {
            "General_Category" ->
                generalCategory(canonicalGeneralCategory(normValue) ?: notFoundValue())
            "Script" -> script(canonicalValue("Script", normValue) ?: notFoundValue())
            else -> {
                if (UnicodeTables.map("values:$property") == null) notFoundValue()
                val canonical = canonicalValue(property, normValue) ?: notFoundValue()
                when (property) {
                    "Age" -> ages(canonical)
                    "Script_Extensions" -> table("scx:$canonical", valueError = true)
                    "Grapheme_Cluster_Break" -> table("gcb:$canonical", valueError = true)
                    "Sentence_Break" -> table("sb:$canonical", valueError = true)
                    "Word_Break" -> table("wb:$canonical", valueError = true)
                    else -> throw UnicodeClassException("Unicode property not found")
                }
            }
        }
    }

    private fun notFoundValue(): Nothing = throw UnicodeClassException("Unicode property value not found")

    private fun canonicalProperty(norm: String): String? = UnicodeTables.map("names")?.get(norm)

    private fun canonicalValue(
        property: String,
        norm: String,
    ): String? = UnicodeTables.map("values:$property")?.get(norm)

    private fun canonicalGeneralCategory(norm: String): String? =
        when (norm) {
            "any" -> "Any"
            "assigned" -> "Assigned"
            "ascii" -> "ASCII"
            else -> canonicalValue("General_Category", norm)
        }

    private fun generalCategory(name: String): CharSet =
        when (name) {
            "Decimal_Number" -> perlDigit()
            "ASCII" -> CharSet.range(0, 0x7F)
            "Any" -> CharSet.range(0, 0x10FFFF)
            "Assigned" -> generalCategory("Unassigned").negate(0x10FFFF)
            else -> table("gc:$name", valueError = true)
        }

    private fun script(name: String): CharSet = table("sc:$name", valueError = true)

    private fun boolProperty(name: String): CharSet =
        when (name) {
            "Decimal_Number" -> perlDigit()
            "White_Space" -> perlSpace()
            else -> table("bool:$name")
        }

    private fun ages(canonical: String): CharSet {
        val last = AGES.indexOf(canonical)
        if (last < 0) notFoundValue()
        return AGES.subList(0, last + 1).fold(CharSet.EMPTY) { set, age -> set.union(table("age:$age")) }
    }

    private fun table(
        name: String,
        valueError: Boolean = false,
    ): CharSet {
        val ranges =
            UnicodeTables.set(name)
                ?: if (valueError) notFoundValue() else throw UnicodeClassException("Unicode property not found")
        return CharSet.of(ranges)
    }

    /** `symbolic_name_normalize`: drops an `is` prefix, spaces, `_` and `-` and non-ASCII, and lowercases. */
    fun normalize(name: String): String {
        val bytes = name.toByteArray(Charsets.UTF_8)
        var start = 0
        var startsWithIs = false
        if (bytes.size >= 2) {
            startsWithIs = (bytes[0] == 'i'.code.toByte() || bytes[0] == 'I'.code.toByte()) &&
                (bytes[1] == 's'.code.toByte() || bytes[1] == 'S'.code.toByte())
            if (startsWithIs) start = 2
        }
        val out = StringBuilder()
        for (i in start..<bytes.size) {
            val b = bytes[i].toInt() and 0xFF
            when {
                b == ' '.code || b == '_'.code || b == '-'.code -> {}
                b in 'A'.code..'Z'.code -> out.append((b + 32).toChar())
                b <= 0x7F -> out.append(b.toChar())
            }
        }
        if (startsWithIs && out.toString() == "c") return "isc"
        return out.toString()
    }
}
