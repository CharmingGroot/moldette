package io.github.charminggroot.moldette.regex

import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertTrue
import kotlin.test.fail

/**
 * Compares [BacktrackRegex] with the reference implementation: whether a
 * pattern is accepted, the capture groups of the first match, and the steps
 * the search takes, as written by `rust/tools/reference-cases` (#196).
 */
class BacktrackCasesTest {
    @Test
    fun matchesTheReferenceImplementationInTheSameSteps() {
        val lines = javaClass.getResource("/reference-cases/backtrack.tsv")?.readText()?.lines() ?: error("cases")
        val failures = ArrayList<String>()
        var pattern = ""
        var regex: BacktrackRegex? = null
        var inputs = 0
        for (line in lines.filter { it.isNotEmpty() }) {
            val fields = line.split('\t')
            val text = JsonText(fields[1]).string()
            if (fields[0] == "P") {
                pattern = text
                regex = null
                val actual =
                    try {
                        regex = BacktrackRegex.compileIfNeeded(pattern, SIZE) ?: fail("`$pattern` needs no backtracking")
                        listOf("ok", if (regex.canMatchEmpty) "empty" else "nonempty")
                    } catch (e: RegexSyntaxException) {
                        listOf("error ${e.kind.name.lowercase()}")
                    }
                if (actual != fields.drop(2)) failures.add("`$pattern`: $actual, Rust ${fields.drop(2)}")
                continue
            }
            inputs++
            val matcher = regex?.matcher(text, STEPS) ?: continue
            val actual =
                when (matcher.find(0)) {
                    BacktrackMatcher.Result.OUT_OF_STEPS -> "limit"
                    BacktrackMatcher.Result.NO_MATCH -> null
                    BacktrackMatcher.Result.MATCH -> regex.captureNames.indices.map(matcher::group)
                }
            val expected = if (fields[2] == "\"limit\"") "limit" else JsonText(fields[2]).captures()
            val steps = STEPS - matcher.steps
            if (actual != expected || steps != fields[3].toLong()) {
                failures.add("`$pattern` on `$text`: $actual in $steps steps, Rust $expected in ${fields[3]}")
            }
        }
        assertTrue(inputs > 3000, "inputs were read")
        assertEquals(emptyList(), failures.take(20), "${failures.size} differences")
    }

    private companion object {
        const val STEPS = 20_000L
        const val SIZE = 10L shl 20
    }
}
