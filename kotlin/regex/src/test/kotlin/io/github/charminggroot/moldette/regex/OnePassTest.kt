package io.github.charminggroot.moldette.regex

import kotlin.random.Random
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertNotNull
import kotlin.test.assertNull
import kotlin.test.assertTrue
import kotlin.test.fail

class OnePassTest {
    private val accessLog =
        """^(?P<remote_addr>\S+) \S+ \S+ \[(?P<time_local>[^\]]+)\] "(?P<method>\S+) (?P<uri>\S+) (?P<protocol>[^"]+)" """ +
            """(?P<status>\d{3}) (?P<bytes>\d+|-) "(?P<referer>[^"]*)" "(?P<agent>[^"]*)" "(?P<forwarded_for>[^"]*)"$"""

    @Test
    fun usesOnePassForAnAccessLogPattern() {
        val regex = RustRegex.compile(accessLog)
        assertNotNull(regex.onePass)
        val line = """192.0.2.1 - - [18/Dec/2026:09:41:00 +0000] "GET /index.html HTTP/1.1" 200 512 "-" "curl/8.0" "-""""
        assertEquals(groupsOf(regex, line), onePassGroupsOf(regex, line))
    }

    @Test
    fun leavesOtherPatternsToRe2j() {
        val patterns =
            listOf(
                "abc", "^abc", "abc$", "^", "^(a*)(a*)$", "^a|b$", "(?m)^a$", "^(?:a?)*$",
                "^a(?-u:\\b)$", "^(?:^a)*$", "^(?:\\z(a)|b?)$",
            )
        for (pattern in patterns) {
            assertNull(RustRegex.compile(pattern).onePass, pattern)
        }
    }

    @Test
    fun acceptsOnePassShapes() {
        for (pattern in listOf("^$", "\\Aa\\z", "^(a+)b$", "^(?i)abc$", "^a{2,4}b$", "^(?:a|b)c$", "^(a)?$", "(?:^a|^b)$", "^x*?y$")) {
            assertNotNull(RustRegex.compile(pattern).onePass, pattern)
        }
    }

    @Test
    fun capturesWhatRe2jCapturesForTheReferencePatterns() {
        val text = javaClass.getResource("/reference-cases/regex.tsv")?.readText() ?: error("cases")
        val patterns = ArrayList<String>()
        val inputs = LinkedHashSet<String>()
        for (line in text.lines().filter { it.isNotEmpty() }) {
            val fields = line.split('\t')
            when (fields[0]) {
                "P" -> if (fields[2] == "ok") patterns.add(JsonText(fields[1]).string())
                "I" -> {
                    inputs.add(JsonText(fields[1]).string())
                    JsonText(fields[2]).captures()?.firstOrNull()?.let { inputs.add(it) }
                }
            }
        }
        var compared = 0
        val failures = ArrayList<String>()
        for (pattern in patterns) {
            val regex =
                try {
                    RustRegex.compile("\\A(?:$pattern)\\z")
                } catch (_: RegexSyntaxException) {
                    continue
                }
            if (regex.onePass == null) continue
            for (input in inputs) {
                compared++
                val expected = groupsOf(regex, input)
                val actual = onePassGroupsOf(regex, input)
                if (actual != expected) failures.add("`$pattern` on `$input`: $actual, RE2/J $expected")
            }
        }
        assertTrue(compared > 1000, "compared $compared matches")
        if (failures.isNotEmpty()) fail("${failures.size} differences:\n" + failures.take(20).joinToString("\n"))
    }

    @Test
    fun capturesWhatRe2jCapturesForRandomPatterns() {
        val random = Random(181)
        var onePass = 0
        var matched = 0
        val failures = ArrayList<String>()
        repeat(5_000) {
            val pattern = "^" + randomPattern(random, 3) + "$"
            val regex = RustRegex.compile(pattern)
            val matcher = regex.onePass ?: return@repeat
            onePass++
            repeat(20) {
                val input = (0 until random.nextInt(8)).map { "ab-é".random(random) }.joinToString("")
                val expected = groupsOf(regex, input)
                val slots = IntArray(matcher.slotCount)
                val actual = if (matcher.match(input, slots)) slotsToGroups(input, slots) else null
                if (actual != null) matched++
                if (actual != expected) failures.add("`$pattern` on `$input`: $actual, RE2/J $expected")
            }
        }
        assertTrue(onePass > 2000 && matched > 3000, "one-pass patterns: $onePass, matches: $matched")
        if (failures.isNotEmpty()) fail("${failures.size} differences:\n" + failures.take(20).joinToString("\n"))
    }

    private fun randomPattern(
        random: Random,
        depth: Int,
    ): String {
        val atoms = listOf("a", "b", "-", "é", "[ab]", "[^a]", ".", "\\w", "(?i:A)")
        if (depth == 0) return atoms.random(random)
        return when (random.nextInt(7)) {
            0 -> randomPattern(random, depth - 1) + randomPattern(random, depth - 1)
            1 -> randomPattern(random, depth - 1) + "|" + randomPattern(random, depth - 1)
            2 -> "(" + randomPattern(random, depth - 1) + ")"
            3 -> "(?:" + randomPattern(random, depth - 1) + ")" + listOf("*", "+", "?", "*?", "+?", "??").random(random)
            4 -> "(" + randomPattern(random, depth - 1) + ")" + listOf("{2}", "{1,3}", "{0,2}?", "{2,}").random(random)
            5 -> randomPattern(random, depth - 1) + "$"
            else -> atoms.random(random)
        }
    }

    private fun groupsOf(
        regex: RustRegex,
        input: String,
    ): List<String?>? {
        val matcher = regex.compiled.matcher(input)
        return if (matcher.find()) (0..matcher.groupCount()).map { matcher.group(it) } else null
    }

    private fun onePassGroupsOf(
        regex: RustRegex,
        input: String,
    ): List<String?>? {
        val matcher = regex.onePass!!
        val slots = IntArray(matcher.slotCount)
        return if (matcher.match(input, slots)) slotsToGroups(input, slots) else null
    }

    private fun slotsToGroups(
        input: String,
        slots: IntArray,
    ): List<String?> = (0 until slots.size / 2).map { if (slots[it * 2] < 0) null else input.substring(slots[it * 2], slots[it * 2 + 1]) }
}
