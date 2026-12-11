package io.github.charminggroot.moldette.framing

import io.github.charminggroot.moldette.core.PatternErrorKind
import io.github.charminggroot.moldette.core.SpecException
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFailsWith
import kotlin.test.assertNull
import kotlin.test.assertSame
import kotlin.test.assertTrue

class FramingTest {
    private data class Framed(
        val records: List<String>,
        val error: Pair<FrameErrorKind, Long>?,
    )

    private fun frameIn(
        framer: () -> Framer,
        input: ByteArray,
        chunk: Int,
    ): Framed {
        val target = framer()
        val records = ArrayList<String>()
        return try {
            var from = 0
            while (from < input.size) {
                val to = minOf(input.size, from + maxOf(chunk, 1))
                target.push(input.copyOfRange(from, to)) { records.add(it) }
                from = to
            }
            target.finish { records.add(it) }
            Framed(records, null)
        } catch (err: FrameException) {
            Framed(records, err.kind to err.record)
        }
    }

    private fun frame(
        framer: () -> Framer,
        input: ByteArray,
    ): Framed {
        val whole = frameIn(framer, input, input.size)
        for (chunk in 1 until input.size) assertEquals(whole, frameIn(framer, input, chunk), "chunks of $chunk")
        return whole
    }

    private fun records(
        framer: () -> Framer,
        input: String,
    ): List<String> {
        val framed = frame(framer, input.toByteArray())
        assertNull(framed.error, input)
        return framed.records
    }

    private fun error(
        framer: () -> Framer,
        input: ByteArray,
    ): Triple<List<String>, FrameErrorKind, Long> {
        val framed = frame(framer, input)
        val (kind, record) = framed.error ?: error("framing fails")
        return Triple(framed.records, kind, record)
    }

    private fun bytes(vararg values: Int): ByteArray = ByteArray(values.size) { values[it].toByte() }

    @Test
    fun linesSplitOnLineBreaksInAnyChunks() {
        val lines = Framer::lines
        assertEquals(listOf("a", "b", "", "c"), records(lines, "a\nb\r\n\nc"))
        assertEquals(listOf("a"), records(lines, "a\n"))
        assertEquals(listOf("é", "가나"), records(lines, "é\n가나\n"))
        assertTrue(records(lines, "").isEmpty())
    }

    @Test
    fun recordsBeforeAnInvalidSequenceAreKept() {
        val input = "ab".toByteArray() + bytes(0xFF) + "cd\n".toByteArray()
        assertEquals(Triple(emptyList(), FrameErrorKind.InvalidUtf8, 1L), error({ Framer.lines().maxRecordLen(3) }, input))
        val json = "1 \"a".toByteArray() + bytes(0xC3)
        assertEquals(Triple(listOf("1"), FrameErrorKind.InvalidUtf8, 2L), error(Framer::json, json))
    }

    @Test
    fun replaceSubstitutesEachMaximalInvalidSequence() {
        val replace = { Framer.lines().invalidBytes(InvalidBytes.REPLACE) }
        val input =
            "a\n".toByteArray() + bytes(0xFF) + "\n".toByteArray() + bytes(0xE0, 0x80) + "b".toByteArray() +
                bytes(0xF0, 0x9F, 0x98, 0xED, 0xA0, 0x80) + "\nc".toByteArray() + bytes(0xF0, 0x9F)
        assertEquals(
            Framed(listOf("a", "\uFFFD", "\uFFFD\uFFFDb\uFFFD\uFFFD\uFFFD\uFFFD", "c\uFFFD"), null),
            frame(replace, input),
        )
        for (chunk in 1..input.size) {
            val framer = replace()
            var from = 0
            while (from < input.size) {
                val to = minOf(input.size, from + chunk)
                framer.push(input.copyOfRange(from, to)) {}
                from = to
            }
            framer.finish {}
            assertEquals(8L, framer.replacements, "chunks of $chunk")
        }
    }

    @Test
    fun aByteOrderMarkIsDroppedOnlyAtTheStart() {
        assertEquals(listOf("a", "\uFEFFb"), records(Framer::lines, "\uFEFFa\n\uFEFFb"))
        val replace = { Framer.lines().invalidBytes(InvalidBytes.REPLACE) }
        assertEquals(Framed(listOf("\uFFFD\uFEFFa"), null), frame(replace, bytes(0xFF, 0xEF, 0xBB, 0xBF) + "a".toByteArray()))
    }

    @Test
    fun linesStopAtARecordThatIsNotUtf8() {
        val input = "a\n".toByteArray() + bytes(0xFF) + "\nb\n".toByteArray()
        assertEquals(Triple(listOf("a"), FrameErrorKind.InvalidUtf8, 2L), error(Framer::lines, input))
    }

    @Test
    fun multilineAppendsLinesUntilTheNextRecordStart() {
        val multiline = { Framer.multiline("""^\d{4}-\d{2}-\d{2} """) }
        assertEquals(
            listOf("2026-11-22 failed\n  at a\n  at b", "2026-11-22 next\ntrailing"),
            records(multiline, "2026-11-22 failed\n  at a\r\n  at b\n2026-11-22 next\ntrailing"),
        )
        assertEquals(listOf("orphan\n  more", "2026-11-22 x"), records(multiline, "orphan\n  more\n2026-11-22 x\n"))
    }

    @Test
    fun multilineRejectsAnInvalidStartPattern() {
        val err = assertFailsWith<SpecException.InvalidPattern> { Framer.multiline("(") }
        assertEquals(Triple("record_start", "(", PatternErrorKind.SYNTAX), Triple(err.name, err.pattern, err.kind))
        val nested = assertFailsWith<SpecException.InvalidPattern> { Framer.multiline("a++") }
        assertEquals(PatternErrorKind.NESTED_REPETITION, nested.kind)
    }

    @Test
    fun jsonTakesEachValueOfAStream() {
        val json = Framer::json
        assertEquals(
            listOf("{\"a\":1}", "{\"b\":\"x}\\\"\"}", "[1,[2]]", "\"s\"", "3", "true"),
            records(json, "{\"a\":1} {\"b\":\"x}\\\"\"}\n[1,[2]]\t\"s\" 3 true\n"),
        )
        assertTrue(records(json, " \n ").isEmpty())
    }

    @Test
    fun jsonTakesEachElementOfATopLevelArray() {
        val json = Framer::json
        assertEquals(
            listOf("{\"a\":[1,2]}", "\"x\\\"]\"", "3", "null"),
            records(json, " [ {\"a\":[1,2]}, \"x\\\"]\" ,3 , null ]\n"),
        )
        assertTrue(records(json, "[ ]").isEmpty())
    }

    @Test
    fun jsonStopsAtABrokenStructure() {
        val json = Framer::json
        val one = listOf("1")
        assertEquals(Triple(one, FrameErrorKind.UnexpectedJson(']'.code), 2L), error(json, "[1,]".toByteArray()))
        assertEquals(Triple(one, FrameErrorKind.UnexpectedJson('2'.code), 2L), error(json, "[1 2]".toByteArray()))
        assertEquals(Triple(one, FrameErrorKind.UnexpectedJson('2'.code), 2L), error(json, "[1] 2".toByteArray()))
        assertEquals(Triple(emptyList<String>(), FrameErrorKind.UnterminatedJson, 1L), error(json, "{\"a\":1".toByteArray()))
        assertEquals(Triple(one, FrameErrorKind.UnterminatedJson, 2L), error(json, "[1,".toByteArray()))
        assertEquals(Triple(emptyList<String>(), FrameErrorKind.UnexpectedJson('}'.code), 1L), error(json, "}".toByteArray()))
    }

    @Test
    fun jsonSeparatesAdjacentValuesAndReadsEscapes() {
        val json = Framer::json
        assertEquals(listOf("""{"a":1}""", """{"b":2}"""), records(json, """{"a":1}{"b":2}"""))
        assertEquals(listOf(""""a\\"""", "1"), records(json, """"a\\" 1"""))
        assertEquals(listOf("1", """{"a":1}""", "2", """"x""""), records(json, """1{"a":1}2"x""""))
    }

    @Test
    fun jsonStopsAtABracketThatDoesNotMatch() {
        val json = Framer::json
        val none = emptyList<String>()
        assertEquals(Triple(none, FrameErrorKind.UnexpectedJson(']'.code), 1L), error(json, "{]".toByteArray()))
        assertEquals(Triple(none, FrameErrorKind.UnexpectedJson('}'.code), 1L), error(json, """{"a":[1} {"b":2}""".toByteArray()))
        assertEquals(Triple(none, FrameErrorKind.UnexpectedJson(']'.code), 1L), error(json, """[{"a":1]""".toByteArray()))
    }

    @Test
    fun jsonFailsAnArrayLeftOpen() {
        val json = Framer::json
        val one = listOf("1")
        assertEquals(Triple(emptyList<String>(), FrameErrorKind.UnterminatedJson, 1L), error(json, "[".toByteArray()))
        assertEquals(Triple(one, FrameErrorKind.UnterminatedJson, 2L), error(json, "[1".toByteArray()))
        assertEquals(Triple(listOf("""{"a":1}"""), FrameErrorKind.UnterminatedJson, 2L), error(json, """[{"a":1}""".toByteArray()))
        assertEquals(Triple(one, FrameErrorKind.UnterminatedJson, 2L), error(json, "[1,".toByteArray()))
    }

    @Test
    fun recordsLongerThanTheLimitFail() {
        assertEquals(
            Triple(listOf("abc"), FrameErrorKind.TooLong(3), 2L),
            error({ Framer.lines().maxRecordLen(3) }, "abc\nabcd\n".toByteArray()),
        )
        assertEquals(
            Triple(emptyList<String>(), FrameErrorKind.TooLong(5), 1L),
            error({ Framer.multiline("^S").maxRecordLen(5) }, "S1\n 2\n 3\n".toByteArray()),
        )
        assertEquals(
            Triple(emptyList<String>(), FrameErrorKind.TooLong(5), 1L),
            error({ Framer.json().maxRecordLen(5) }, "{\"a\":\"long\"}".toByteArray()),
        )
    }

    @Test
    fun anUnfinishedRecordFailsOnceItPassesTheLimit() {
        val unfinished =
            listOf(
                Framer.lines() to "abcdefgh",
                Framer.multiline("^S") to "S1\n 22\n 333\n",
                Framer.json() to """{"a":"xxxxxxxx""",
            )
        for ((framer, input) in unfinished) {
            val err = assertFailsWith<FrameException> { framer.maxRecordLen(5).push(input.toByteArray()) {} }
            assertEquals(FrameErrorKind.TooLong(5), err.kind, input)
        }
    }

    @Test
    fun aFramerThatFailedThrowsItsErrorAgain() {
        val framer = Framer.lines()
        val first = assertFailsWith<FrameException> { framer.push(bytes(0xFF, '\n'.code)) {} }
        assertSame(first, assertFailsWith<FrameException> { framer.push("a\n".toByteArray()) {} })
        assertSame(first, assertFailsWith<FrameException> { framer.finish {} })
        assertEquals("record 1: not valid UTF-8", first.message)
    }

    @Test
    fun recordsAreCheckedAsUtf8LikeRust() {
        val invalid = listOf(bytes(0xC0, 0xAF), bytes(0xED, 0xA0, 0x80), bytes(0xF4, 0x90, 0x80, 0x80), bytes(0xE2, 0x82))
        for (record in invalid) {
            assertEquals(FrameErrorKind.InvalidUtf8, error(Framer::lines, record + bytes('\n'.code)).second, record.contentToString())
        }
        assertEquals(listOf("😀"), records(Framer::lines, "😀\n"))
    }
}
