package io.github.charminggroot.moldette.regex

import kotlin.test.Test
import kotlin.test.assertTrue
import kotlin.test.fail

/**
 * Compares the translation with the reference implementation: whether a
 * pattern is accepted, the kind of the error when it is not (#194), and the
 * capture groups of the first match in each input, as written by
 * `rust/tools/reference-cases`.
 */
class RustCasesTest {
    private class Case(
        val pattern: String,
        val error: String?,
        val canMatchEmpty: Boolean,
        val matchesEveryText: Boolean,
        val inputs: MutableList<Pair<String, List<String?>?>> = ArrayList(),
    )

    /** Patterns the Rust crate accepts that RE2/J cannot express. */
    private val untranslatable =
        setOf(
            "\\b\\w+\\b",
            "(?R)(?m)^line",
            "\\b{start}",
            "\\<",
            "a{1001}",
        )

    private fun cases(): List<Case> {
        val text = javaClass.getResource("/reference-cases/regex.tsv")?.readText() ?: error("cases")
        val cases = ArrayList<Case>()
        for (line in text.lines().filter { it.isNotEmpty() }) {
            val fields = line.split('\t')
            when (fields[0]) {
                "P" ->
                    cases.add(
                        Case(
                            JsonText(fields[1]).string(),
                            fields[2].removePrefix("error ").takeIf { it != "ok" },
                            fields.getOrNull(3).let { it == "empty" || it == "every" },
                            fields.getOrNull(3) == "every",
                        ),
                    )
                "I" -> cases.last().inputs.add(JsonText(fields[1]).string() to JsonText(fields[2]).captures())
                else -> error("line `$line`")
            }
        }
        return cases
    }

    @Test
    fun matchesTheRustRegexCrate() {
        val cases = cases()
        assertTrue(cases.size > 150, "cases were read")
        val failures = ArrayList<String>()
        for (case in cases) {
            if (RustRegex.matchesEveryText(case.pattern) != case.matchesEveryText) {
                failures.add("${show(case.pattern)}: matches every text ${!case.matchesEveryText}, Rust ${case.matchesEveryText}")
            }
            if (case.matchesEveryText && case.inputs.any { (_, captures) -> captures == null }) {
                failures.add("${show(case.pattern)}: has an input without a match")
            }
            val compiled =
                try {
                    RustRegex.compile(case.pattern)
                } catch (e: RegexSyntaxException) {
                    val kind = e.kind.name.lowercase()
                    when {
                        case.error == kind -> {}
                        case.error == null && case.pattern in untranslatable && kind == "limit" -> {}
                        else -> failures.add("${show(case.pattern)}: rejected as $kind (${e.message}), Rust ${case.error ?: "accepts it"}")
                    }
                    continue
                }
            if (case.error != null) {
                failures.add("${show(case.pattern)}: accepted, Rust rejects it as ${case.error}")
                continue
            }
            if (case.pattern in untranslatable) failures.add("${show(case.pattern)}: expected to be rejected")
            if (compiled.canMatchEmpty != case.canMatchEmpty) {
                failures.add("${show(case.pattern)}: can match empty ${compiled.canMatchEmpty}, Rust ${case.canMatchEmpty}")
            }
            for ((input, expected) in case.inputs) {
                val matcher = compiled.compiled.matcher(input)
                val actual = if (matcher.find()) (0..matcher.groupCount()).map { matcher.group(it) } else null
                if (actual != expected) {
                    failures.add("${show(case.pattern)} on ${show(input)}: $actual, Rust $expected")
                }
            }
        }
        if (failures.isNotEmpty()) fail("${failures.size} differences:\n" + failures.joinToString("\n"))
    }

    private fun show(text: String): String = "`" + text.replace("\n", "\\n") + "`"
}

/** Reads the JSON strings, `null` and arrays of them that serde_json writes. */
internal class JsonText(
    private val text: String,
) {
    private var pos = 0

    fun string(): String {
        check(text[pos] == '"')
        pos++
        val out = StringBuilder()
        while (text[pos] != '"') {
            val c = text[pos++]
            if (c != '\\') {
                out.append(c)
                continue
            }
            when (val e = text[pos++]) {
                '"', '\\', '/' -> out.append(e)
                'b' -> out.append('\b')
                'f' -> out.append('\u000C')
                'n' -> out.append('\n')
                'r' -> out.append('\r')
                't' -> out.append('\t')
                'u' -> {
                    out.append(text.substring(pos, pos + 4).toInt(16).toChar())
                    pos += 4
                }
                else -> error("escape `$e`")
            }
        }
        pos++
        return out.toString()
    }

    fun captures(): List<String?>? {
        if (text.startsWith("null", pos)) return null
        check(text[pos++] == '[')
        val out = ArrayList<String?>()
        while (text[pos] != ']') {
            if (text.startsWith("null", pos)) {
                out.add(null)
                pos += 4
            } else {
                out.add(string())
            }
            if (text[pos] == ',') pos++
        }
        return out
    }
}

class TablesVersionTest {
    @Test
    fun tablesComeFromTheLockedRegexSyntax() {
        val tables =
            UnicodeTables::class.java.getResource("regex-syntax.version")?.readText()?.trim() ?: error("version")
        val lock = java.io.File("../../rust/Cargo.lock").readText()
        val locked = Regex("name = \"regex-syntax\"\\nversion = \"([^\"]+)\"").find(lock)?.groupValues?.get(1)
        kotlin.test.assertEquals(
            locked,
            tables,
            "write the tables and the cases again for regex-syntax $locked; see specification/reference-cases/README.md",
        )
    }
}
