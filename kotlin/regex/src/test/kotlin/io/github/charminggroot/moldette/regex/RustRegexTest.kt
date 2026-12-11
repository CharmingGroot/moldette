package io.github.charminggroot.moldette.regex

import kotlin.test.Test
import kotlin.test.assertContains
import kotlin.test.assertEquals
import kotlin.test.assertFailsWith
import kotlin.test.assertTrue

class RustRegexTest {
    @Test
    fun namesCaptureGroupsByIndex() {
        val regex = RustRegex.compile("(?P<year>\\d{4})-(\\d{2})-(?<day>\\d{2})")
        assertEquals(listOf(null, "year", null, "day"), regex.captureNames)
        assertEquals(4, regex.captureCount)
        @Suppress("UNCHECKED_CAST")
        val names = regex.captureNames as MutableList<String?>
        assertFailsWith<UnsupportedOperationException> { names[1] = "month" }
        val matcher = regex.compiled.matcher("on 2026-12-04")
        assertTrue(matcher.find())
        assertEquals("2026", matcher.group(1))
    }

    @Test
    fun rejectsWhatRe2jCannotExpressWithAHint() {
        val err = assertFailsWith<RegexSyntaxException> { RustRegex.compile("\\bword\\b") }
        assertContains(err.message ?: "", "(?-u:\\b)")
        assertEquals("\\bword\\b", err.pattern)
        RustRegex.compile("(?-u:\\b)word(?-u:\\b)")
    }

    @Test
    fun rejectsInvalidPatterns() {
        for (pattern in listOf("a{", "(?P<a>x)(?P<a>y)", "\\1", "[z-a]", "(?=a)", "\ud800")) {
            assertFailsWith<RegexSyntaxException>(pattern) { RustRegex.compile(pattern) }
        }
    }

    @Test
    fun foldsCaseWithTheRustTables() {
        val kelvin = RustRegex.compile("(?i)k").compiled
        assertTrue(kelvin.matcher("\u212A").find())
        val ascii = RustRegex.compile("(?i-u)k").compiled
        assertTrue(!ascii.matcher("\u212A").find())
    }

    @Test
    fun nestingIsLimitedAsInRust() {
        RustRegex.compile("(".repeat(250) + "a" + ")".repeat(250))
        assertFailsWith<RegexSyntaxException> { RustRegex.compile("(".repeat(251) + "a" + ")".repeat(251)) }
    }

    @Test
    fun findsPatternsWithAnEmptyMatch() {
        val cases =
            listOf(
                "" to true,
                "a*" to true,
                "a?" to true,
                "a{0,3}" to true,
                "a{0}" to true,
                "(?-u:\\b)" to true,
                "^" to true,
                "(?i)" to true,
                "a|" to true,
                "(?:a|b*)" to true,
                "[^\\s\\S]*" to true,
                "^a*$" to true,
                "a" to false,
                "a+" to false,
                "a{1,3}" to false,
                "(?:a|b)c*" to false,
                "(?-u:\\b)\\w+(?-u:\\b)" to false,
                "[^\\s\\S]" to false,
            )
        for ((pattern, expected) in cases) assertEquals(expected, RustRegex.compile(pattern).canMatchEmpty, pattern)
    }
}
