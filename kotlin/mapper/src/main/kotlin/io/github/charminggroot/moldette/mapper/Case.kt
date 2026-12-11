package io.github.charminggroot.moldette.mapper

import java.util.Arrays

/**
 * The full case mappings of the `lowercase` and `uppercase` ops, read from
 * `case.tsv`, which `generate_case_tables.py` writes from the Unicode
 * Character Database (#209).
 */
internal object Case {
    private val lowerKeys: IntArray
    private val lowerValues: Array<String>
    private val upperKeys: IntArray
    private val upperValues: Array<String>
    private val finalSigma: Int
    private val finalSigmaValue: String
    private val cased: IntArray
    private val caseIgnorable: IntArray

    init {
        val text =
            Case::class.java.getResourceAsStream("case.tsv")?.use { String(it.readBytes(), Charsets.UTF_8) }
                ?: error("case.tsv is missing")
        val lower = ArrayList<Pair<Int, String>>()
        val upper = ArrayList<Pair<Int, String>>()
        val casedRanges = ArrayList<Int>()
        val ignorableRanges = ArrayList<Int>()
        var sigma: Pair<Int, String>? = null
        for (line in text.lines()) {
            val fields = line.split(' ')
            if (fields[0] == "unicode" || line.isEmpty()) continue
            val codes = fields.drop(1).map { it.toInt(16) }
            val mapped = { buildString { for (c in codes.drop(1)) appendCodePoint(c) } }
            when (fields[0]) {
                "lower" -> lower.add(codes[0] to mapped())
                "upper" -> upper.add(codes[0] to mapped())
                "final_sigma" -> sigma = codes[0] to mapped()
                "cased" -> casedRanges.addAll(codes)
                "case_ignorable" -> ignorableRanges.addAll(codes)
                else -> error("case.tsv: unknown line `$line`")
            }
        }
        lowerKeys = lower.map { it.first }.toIntArray()
        lowerValues = lower.map { it.second }.toTypedArray()
        upperKeys = upper.map { it.first }.toIntArray()
        upperValues = upper.map { it.second }.toTypedArray()
        val (sigmaKey, sigmaValue) = sigma ?: error("case.tsv has no final_sigma line")
        finalSigma = sigmaKey
        finalSigmaValue = sigmaValue
        cased = casedRanges.toIntArray()
        caseIgnorable = ignorableRanges.toIntArray()
    }

    fun lowercase(text: String): String = convert(text, lowerKeys, lowerValues, true)

    fun uppercase(text: String): String = convert(text, upperKeys, upperValues, false)

    private fun convert(
        text: String,
        keys: IntArray,
        values: Array<String>,
        withFinalSigma: Boolean,
    ): String {
        var out: StringBuilder? = null
        var i = 0
        while (i < text.length) {
            val c = text.codePointAt(i)
            val size = Character.charCount(c)
            val index = Arrays.binarySearch(keys, c)
            if (index >= 0) {
                val builder = out ?: StringBuilder(text.length).append(text, 0, i).also { out = it }
                builder.append(if (withFinalSigma && c == finalSigma && endsWord(text, i, size)) finalSigmaValue else values[index])
            } else {
                out?.appendCodePoint(c)
            }
            i += size
        }
        return out?.toString() ?: text
    }

    /**
     * Final_Sigma of the Unicode Standard, table 3-17: the nearest character
     * before `at` that is not Case_Ignorable is Cased, and the nearest after it
     * is not.
     */
    private fun endsWord(
        text: String,
        at: Int,
        size: Int,
    ): Boolean {
        var before = at
        var previous = -1
        while (before > 0) {
            val c = text.codePointBefore(before)
            before -= Character.charCount(c)
            if (!within(caseIgnorable, c)) {
                previous = c
                break
            }
        }
        if (previous < 0 || !within(cased, previous)) return false
        var after = at + size
        while (after < text.length) {
            val c = text.codePointAt(after)
            after += Character.charCount(c)
            if (!within(caseIgnorable, c)) return !within(cased, c)
        }
        return true
    }

    private fun within(
        ranges: IntArray,
        c: Int,
    ): Boolean {
        var low = 0
        var high = ranges.size / 2 - 1
        while (low <= high) {
            val middle = (low + high) ushr 1
            when {
                ranges[middle * 2 + 1] < c -> low = middle + 1
                ranges[middle * 2] > c -> high = middle - 1
                else -> return true
            }
        }
        return false
    }
}
