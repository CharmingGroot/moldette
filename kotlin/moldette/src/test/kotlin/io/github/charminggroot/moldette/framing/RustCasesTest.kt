package io.github.charminggroot.moldette.framing

import kotlin.test.Test
import kotlin.test.assertTrue
import kotlin.test.fail

/**
 * Compares framing with the Rust implementation, as written by
 * `rust/tools/reference-cases`. Each input is framed whole and in chunks of
 * three bytes, which differ when a record passes the limit before it ends.
 */
class RustCasesTest {
    @Test
    fun framesAsTheRustImplementationDoes() {
        val lines =
            javaClass.getResource("/reference-cases/framing.tsv")?.readText()?.split('\n')?.filter { it.isNotEmpty() } ?: error("cases")
        assertTrue(lines.size > 5000, "cases were read")
        val failures = ArrayList<String>()
        for (line in lines) {
            val columns = line.split('\t')
            val input = unhex(columns[1])
            for ((chunk, expected) in listOf(input.size to "${columns[2]}\t${columns[3]}", 3 to "${columns[4]}\t${columns[5]}")) {
                val actual = frame(framer(columns[0]), input, chunk)
                if (actual != expected) failures.add("${columns[0]} ${columns[1]} in chunks of $chunk: $actual, Rust $expected")
            }
        }
        if (failures.isNotEmpty()) fail("${failures.size} differences:\n" + failures.take(40).joinToString("\n"))
    }

    private fun framer(label: String): Framer {
        val name = label.substringBefore('@').substringBefore('+')
        var framer =
            when (name.substringBefore('/')) {
                "lines" -> FramerBuilder.lines()
                "json" -> FramerBuilder.json()
                else -> FramerBuilder.multiline("^S")
            }
        if ("+replace" in label) framer = framer.invalidBytes(InvalidBytes.REPLACE)
        if ('/' in name) framer = framer.maxRecordLen(name.substringAfter('/').toInt())
        if ('@' in label) framer = framer.encoding(label.substringAfter('@'))
        return framer.build()
    }

    private fun frame(
        framer: Framer,
        input: ByteArray,
        chunk: Int,
    ): String {
        val records = ArrayList<String>()
        val status =
            try {
                var from = 0
                while (from < input.size) {
                    val to = minOf(input.size, from + maxOf(chunk, 1))
                    framer.push(input.copyOfRange(from, to)) { records.add(hex(it.toByteArray())) }
                    from = to
                }
                framer.finish { records.add(hex(it.toByteArray())) }
                "ok"
            } catch (err: FrameException) {
                val kind =
                    when (val kind = err.kind) {
                        FrameErrorKind.InvalidUtf8 -> "invalid_utf8"
                        is FrameErrorKind.InvalidEncoding -> "invalid_encoding ${kind.name}"
                        is FrameErrorKind.TooLong -> "too_long ${kind.limit}"
                        is FrameErrorKind.UnexpectedJson -> "unexpected %02x".format(kind.byte)
                        FrameErrorKind.UnterminatedJson -> "unterminated"
                    }
                "$kind:${err.record}"
            }
        val replaced = if (framer.replacements > 0) " replaced ${framer.replacements}" else ""
        return status + replaced + "\t" + records.joinToString(",")
    }

    private fun hex(bytes: ByteArray): String = bytes.joinToString("") { "%02x".format(it) }

    private fun unhex(text: String): ByteArray = ByteArray(text.length / 2) { text.substring(2 * it, 2 * it + 2).toInt(16).toByte() }
}
