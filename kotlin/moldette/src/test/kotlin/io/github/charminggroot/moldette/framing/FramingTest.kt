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
        framer: FramerBuilder,
        input: ByteArray,
        chunk: Int,
    ): Framed {
        val target = framer.build()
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
        framer: FramerBuilder,
        input: ByteArray,
    ): Framed {
        val whole = frameIn(framer, input, input.size)
        for (chunk in 1 until input.size) assertEquals(whole, frameIn(framer, input, chunk), "chunks of $chunk")
        return whole
    }

    private fun records(
        framer: FramerBuilder,
        input: String,
    ): List<String> {
        val framed = frame(framer, input.toByteArray())
        assertNull(framed.error, input)
        return framed.records
    }

    private fun error(
        framer: FramerBuilder,
        input: ByteArray,
    ): Triple<List<String>, FrameErrorKind, Long> {
        val framed = frame(framer, input)
        val (kind, record) = framed.error ?: error("framing fails")
        return Triple(framed.records, kind, record)
    }

    private fun bytes(vararg values: Int): ByteArray = ByteArray(values.size) { values[it].toByte() }

    @Test
    fun linesSplitOnLineBreaksInAnyChunks() {
        val lines = FramerBuilder.lines()
        assertEquals(listOf("a", "b", "", "c"), records(lines, "a\nb\r\n\nc"))
        assertEquals(listOf("a"), records(lines, "a\n"))
        assertEquals(listOf("é", "가나"), records(lines, "é\n가나\n"))
        assertTrue(records(lines, "").isEmpty())
    }

    @Test
    fun recordsBeforeAnInvalidSequenceAreKept() {
        val input = "ab".toByteArray() + bytes(0xFF) + "cd\n".toByteArray()
        assertEquals(Triple(emptyList(), FrameErrorKind.InvalidUtf8, 1L), error(FramerBuilder.lines().maxRecordLen(3), input))
        val json = "1 \"a".toByteArray() + bytes(0xC3)
        assertEquals(Triple(listOf("1"), FrameErrorKind.InvalidUtf8, 2L), error(FramerBuilder.json(), json))
    }

    @Test
    fun replaceSubstitutesEachMaximalInvalidSequence() {
        val replace = FramerBuilder.lines().invalidBytes(InvalidBytes.REPLACE)
        val input =
            "a\n".toByteArray() + bytes(0xFF) + "\n".toByteArray() + bytes(0xE0, 0x80) + "b".toByteArray() +
                bytes(0xF0, 0x9F, 0x98, 0xED, 0xA0, 0x80) + "\nc".toByteArray() + bytes(0xF0, 0x9F)
        assertEquals(
            Framed(listOf("a", "\uFFFD", "\uFFFD\uFFFDb\uFFFD\uFFFD\uFFFD\uFFFD", "c\uFFFD"), null),
            frame(replace, input),
        )
        for (chunk in 1..input.size) {
            val framer = replace.build()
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
        assertEquals(listOf("a", "\uFEFFb"), records(FramerBuilder.lines(), "\uFEFFa\n\uFEFFb"))
        val replace = FramerBuilder.lines().invalidBytes(InvalidBytes.REPLACE)
        assertEquals(Framed(listOf("\uFFFD\uFEFFa"), null), frame(replace, bytes(0xFF, 0xEF, 0xBB, 0xBF) + "a".toByteArray()))
    }

    @Test
    fun linesStopAtARecordThatIsNotUtf8() {
        val input = "a\n".toByteArray() + bytes(0xFF) + "\nb\n".toByteArray()
        assertEquals(Triple(listOf("a"), FrameErrorKind.InvalidUtf8, 2L), error(FramerBuilder.lines(), input))
    }

    @Test
    fun multilineAppendsLinesUntilTheNextRecordStart() {
        val multiline = FramerBuilder.multiline("""^\d{4}-\d{2}-\d{2} """)
        assertEquals(
            listOf("2026-11-22 failed\n  at a\n  at b", "2026-11-22 next\ntrailing"),
            records(multiline, "2026-11-22 failed\n  at a\r\n  at b\n2026-11-22 next\ntrailing"),
        )
        assertEquals(listOf("orphan\n  more", "2026-11-22 x"), records(multiline, "orphan\n  more\n2026-11-22 x\n"))
    }

    @Test
    fun multilineRejectsAnInvalidStartPattern() {
        val err = assertFailsWith<SpecException.InvalidPattern> { FramerBuilder.multiline("(") }
        assertEquals(Triple("record_start", "(", PatternErrorKind.SYNTAX), Triple(err.name, err.pattern, err.kind))
        val nested = assertFailsWith<SpecException.InvalidPattern> { FramerBuilder.multiline("a++") }
        assertEquals(PatternErrorKind.NESTED_REPETITION, nested.kind)
    }

    @Test
    fun jsonTakesEachValueOfAStream() {
        val json = FramerBuilder.json()
        assertEquals(
            listOf("{\"a\":1}", "{\"b\":\"x}\\\"\"}", "[1,[2]]", "\"s\"", "3", "true"),
            records(json, "{\"a\":1} {\"b\":\"x}\\\"\"}\n[1,[2]]\t\"s\" 3 true\n"),
        )
        assertTrue(records(json, " \n ").isEmpty())
    }

    @Test
    fun jsonTakesEachElementOfATopLevelArray() {
        val json = FramerBuilder.json()
        assertEquals(
            listOf("{\"a\":[1,2]}", "\"x\\\"]\"", "3", "null"),
            records(json, " [ {\"a\":[1,2]}, \"x\\\"]\" ,3 , null ]\n"),
        )
        assertTrue(records(json, "[ ]").isEmpty())
    }

    @Test
    fun jsonStopsAtABrokenStructure() {
        val json = FramerBuilder.json()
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
        val json = FramerBuilder.json()
        assertEquals(listOf("""{"a":1}""", """{"b":2}"""), records(json, """{"a":1}{"b":2}"""))
        assertEquals(listOf(""""a\\"""", "1"), records(json, """"a\\" 1"""))
        assertEquals(listOf("1", """{"a":1}""", "2", """"x""""), records(json, """1{"a":1}2"x""""))
    }

    @Test
    fun jsonStopsAtABracketThatDoesNotMatch() {
        val json = FramerBuilder.json()
        val none = emptyList<String>()
        assertEquals(Triple(none, FrameErrorKind.UnexpectedJson(']'.code), 1L), error(json, "{]".toByteArray()))
        assertEquals(Triple(none, FrameErrorKind.UnexpectedJson('}'.code), 1L), error(json, """{"a":[1} {"b":2}""".toByteArray()))
        assertEquals(Triple(none, FrameErrorKind.UnexpectedJson(']'.code), 1L), error(json, """[{"a":1]""".toByteArray()))
    }

    @Test
    fun jsonFailsAnArrayLeftOpen() {
        val json = FramerBuilder.json()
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
            error(FramerBuilder.lines().maxRecordLen(3), "abc\nabcd\n".toByteArray()),
        )
        assertEquals(
            Triple(emptyList<String>(), FrameErrorKind.TooLong(5), 1L),
            error(FramerBuilder.multiline("^S").maxRecordLen(5), "S1\n 2\n 3\n".toByteArray()),
        )
        assertEquals(
            Triple(emptyList<String>(), FrameErrorKind.TooLong(5), 1L),
            error(FramerBuilder.json().maxRecordLen(5), "{\"a\":\"long\"}".toByteArray()),
        )
    }

    @Test
    fun singleByteEncodingsDecodeEachByte() {
        val latin1 = FramerBuilder.lines().encoding(" Latin1 ")
        assertEquals(Framed(listOf("caf\u00E9", "\u20AC"), null), frame(latin1, "caf".toByteArray() + bytes(0xE9, '\n'.code, 0x80)))
        val greek = FramerBuilder.lines().encoding("windows-1253")
        val input = bytes('a'.code, '\n'.code, 0xAA, '\n'.code)
        assertEquals(Triple(listOf("a"), FrameErrorKind.InvalidEncoding("windows-1253"), 2L), error(greek, input))
        assertEquals(Framed(listOf("a", "\uFFFD"), null), frame(greek.invalidBytes(InvalidBytes.REPLACE), input))
    }

    @Test
    fun utf16DropsItsByteOrderMarkAndReplacesLoneSurrogates() {
        val le = FramerBuilder.lines().encoding("utf-16le")
        assertEquals(
            Framed(listOf("a", "\uFEFFb"), null),
            frame(le, bytes(0xFF, 0xFE, 'a'.code, 0, '\n'.code, 0, 0xFF, 0xFE, 'b'.code, 0)),
        )
        val be = FramerBuilder.lines().encoding("UTF-16BE").invalidBytes(InvalidBytes.REPLACE)
        assertEquals(
            Framed(listOf("\uFFFDa", "\uFFFD"), null),
            frame(be, bytes(0xD8, 0x00, 0x00, 'a'.code, 0x00, '\n'.code, 0x00)),
        )
    }

    @Test
    fun multiByteEncodingsKeepStateAcrossChunks() {
        val eucKr = FramerBuilder.lines().encoding("euc-kr")
        assertEquals(
            Framed(listOf("\uD55C\uAE00", "\uB620"), null),
            frame(eucKr, bytes(0xC7, 0xD1, 0xB1, 0xDB, '\n'.code, 0x8C, 0x63, '\n'.code)),
        )
        val iso2022Jp = FramerBuilder.lines().encoding("iso-2022-jp")
        assertEquals(
            Framed(listOf("a\u3053\u3093b", "\uFF71"), null),
            frame(iso2022Jp, "a\u001B\$B\$3\$s\u001B(Bb\n\u001B(I1".toByteArray()),
        )
        val shiftJis = FramerBuilder.lines().encoding("sjis").invalidBytes(InvalidBytes.REPLACE)
        assertEquals(Framed(listOf("\u3042\uFFFD a\uFF71"), null), frame(shiftJis, bytes(0x82, 0xA0, 0x81, ' '.code, 'a'.code, 0xB1)))
    }

    @Test
    fun encodingRejectsOtherLabels() {
        for (label in listOf("iso-2022-kr", "replacement", "utf-7", "")) {
            val err = assertFailsWith<SpecException.InvalidArgument>(label) { FramerBuilder.lines().encoding(label) }
            assertEquals("encoding" to label, err.name to err.value)
        }
        assertEquals(listOf("a"), records(FramerBuilder.lines().encoding("utf8"), "\uFEFFa"))
    }

    @Test
    fun encodingTablesMatchTheLockedVersion() {
        val version = Encodings::class.java.getResource("encoding_rs.version")?.readText()?.trim() ?: error("version")
        val lock = java.io.File("../../rust/Cargo.lock").readText()
        assertTrue("name = \"encoding_rs\"\nversion = \"$version\"" in lock, "encoding_rs $version is locked")
    }

    @Test
    fun aCarriageReturnAtTheEndOfALineIsNotCounted() {
        val lines = FramerBuilder.lines().maxRecordLen(3)
        assertEquals(listOf("abc", "abc"), records(lines, "abc\r\nabc\r"))
        assertEquals(
            Triple(listOf("abc"), FrameErrorKind.TooLong(3), 2L),
            error(lines, "abc\r\nabcd\r\n".toByteArray()),
        )
        assertEquals(
            Triple(emptyList<String>(), FrameErrorKind.TooLong(3), 1L),
            error(lines, "abc\rd\n".toByteArray()),
        )
        assertEquals(listOf("S12", "S34"), records(FramerBuilder.multiline("^S").maxRecordLen(3), "S12\r\nS34\r\n"))
    }

    @Test
    fun anUnfinishedRecordFailsOnceItPassesTheLimit() {
        val unfinished =
            listOf(
                FramerBuilder.lines() to "abcdefgh",
                FramerBuilder.multiline("^S") to "S1\n 22\n 333\n",
                FramerBuilder.json() to """{"a":"xxxxxxxx""",
            )
        for ((framer, input) in unfinished) {
            val err = assertFailsWith<FrameException> { framer.maxRecordLen(5).build().push(input.toByteArray()) {} }
            assertEquals(FrameErrorKind.TooLong(5), err.kind, input)
        }
    }

    @Test
    fun aFramerThatFailedThrowsItsErrorAgain() {
        val framer = FramerBuilder.lines().build()
        val first = assertFailsWith<FrameException> { framer.push(bytes(0xFF, '\n'.code)) {} }
        assertSame(first, assertFailsWith<FrameException> { framer.push("a\n".toByteArray()) {} })
        assertSame(first, assertFailsWith<FrameException> { framer.finish {} })
        assertEquals("record 1: not valid UTF-8", first.message)
    }

    @Test
    fun recordsAreCheckedAsUtf8LikeRust() {
        val invalid = listOf(bytes(0xC0, 0xAF), bytes(0xED, 0xA0, 0x80), bytes(0xF4, 0x90, 0x80, 0x80), bytes(0xE2, 0x82))
        for (record in invalid) {
            assertEquals(FrameErrorKind.InvalidUtf8, error(FramerBuilder.lines(), record + bytes('\n'.code)).second, record.contentToString())
        }
        assertEquals(listOf("😀"), records(FramerBuilder.lines(), "😀\n"))
    }
}
