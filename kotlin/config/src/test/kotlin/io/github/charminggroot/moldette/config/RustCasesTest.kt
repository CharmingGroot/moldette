package io.github.charminggroot.moldette.config

import com.fasterxml.jackson.core.JsonFactory
import kotlin.test.Test
import kotlin.test.assertTrue
import kotlin.test.fail

/**
 * Compares loading and building configurations, and changes to their lines,
 * with the Rust implementation, as written by `rust/tools/reference-cases`.
 */
class RustCasesTest {
    private val registry = registry()

    @Test
    fun loadsAndBuildsAsTheRustImplementationDoes() {
        val lines = javaClass.getResource("/reference-cases/config.tsv")?.readText()?.split('\n')?.filter { it.isNotEmpty() } ?: error("cases")
        assertTrue(lines.size > 10_000, "cases were read")
        val bases = HashMap<String, Pair<String, String>>()
        val failures = ArrayList<String>()
        for (line in lines) {
            val columns = line.split('\t', limit = 4)
            if (columns[0] == "B") {
                bases[columns[1]] = columns[2] to jsonString(columns[3])
                continue
            }
            val (format, base) = bases.getValue(columns[1])
            val change = columns[2]
            val expected = jsonString(columns[3])
            val actual = outcome(format, if (change == "-") base else apply(base, change))
            if (actual != expected) failures.add("base ${columns[1]} $change:\n  Kotlin $actual\n  Rust   $expected")
        }
        if (failures.isNotEmpty()) fail("${failures.size} differences:\n" + failures.take(60).joinToString("\n"))
    }

    private fun outcome(
        format: String,
        text: String,
    ): String {
        val config =
            try {
                if (format == "yaml") Config.fromYaml(text) else Config.fromJson(text)
            } catch (err: LoadException) {
                return "load ${error(err)}"
            }
        val specs =
            try {
                config.build(registry)
            } catch (err: LoadException) {
                return "build ${error(err)}"
            }
        return built(specs)
    }

    private fun condition(entry: LineageCondition): String =
        when (entry) {
            is LineageCondition.All -> entry.conditions.joinToString("; ", "all(", ")", transform = ::condition)
            is LineageCondition.Any -> entry.conditions.joinToString("; ", "any(", ")", transform = ::condition)
            is LineageCondition.Test -> {
                val test =
                    when (val test = entry.test) {
                        is TestEntry.Equals -> "equals:${test.text}"
                        is TestEntry.In -> "in:[${test.texts.joinToString(",")}]"
                        is TestEntry.Matches -> "matches:${test.pattern}"
                        is TestEntry.Exists -> "exists:${test.isExpected}"
                        is TestEntry.Compare -> "${test.comparison.key}:${test.number}"
                    }
                "${entry.field} ops=[${entry.ops.joinToString(",")}] $test origin=${origin(entry.origin)}${classified(entry.classifier)}"
            }
        }

    private fun classified(classifier: Int?): String = classifier?.let { " classifier=$it" }.orEmpty()

    private fun read(
        label: String,
        read: LineageRead,
    ): String = "\n  $label ${read.field} fallback=${read.isFallback} origin=${origin(read.origin)}${classified(read.classifier)}"

    private fun source(source: LineageSource): String =
        when (source) {
            LineageSource.From -> "from"
            LineageSource.Coalesce -> "coalesce"
            is LineageSource.Constant -> "constant:${source.value}"
            is LineageSource.Template -> "template:${source.template}"
            is LineageSource.Candidates ->
                source.candidates.joinToString("; ", "candidates(", ")") { candidate ->
                    val reads = candidate.reads.joinToString(",") { it.field }
                    "${source(candidate.source)} reads=[$reads] ops=[${candidate.ops.joinToString(",")}]"
                }
            LineageSource.SameName -> "same_name"
            LineageSource.Absent -> "absent"
        }

    private fun origin(paths: List<LineagePath>): String = paths.joinToString(">") { "${it.format}:${it.path}" }

    private fun error(err: LoadException): String = if (err.kind is LoadErrorKind.Syntax) "syntax" else err.message.orEmpty()

    private fun built(specs: Specs): String =
        buildString {
            append("ok ").append(specs.digest)
            for (diagnostic in specs.report.diagnostics) {
                append('\n').append(diagnostic.severity.name.lowercase()).append(' ').append(diagnostic.message)
            }
            val lineage = specs.lineage ?: return@buildString
            append("\nlineage ${lineage.schema} ${lineage.version}")
            for (classifier in lineage.classifiers) {
                append("\nclassifier ${classifier.fields.joinToString(",")} ${source(classifier.source)} ops=[${classifier.ops.joinToString(",")}]")
                classifier.reads.forEach { append(read("read", it)) }
                classifier.tested.forEach { append(read("tested", it)) }
            }
            for (field in lineage.fields) {
                append("\nfield ${field.name} ${source(field.source)} ops=[${field.ops.joinToString(",")}] default=${field.default ?: "-"}")
                field.reads.forEach { append(read("read", it)) }
                field.condition?.let { append("\n  when ${condition(it)}") }
            }
        }

    private fun apply(
        text: String,
        change: String,
    ): String {
        val lines = text.split('\n').toMutableList()
        val parts = change.split(':', limit = 3)
        val n = parts[1].toInt()
        when (parts[0]) {
            "del" -> lines.removeAt(n)
            "dup" -> lines.add(n, lines[n])
            "ind" -> lines[n] = " " + lines[n]
            else -> {
                val line = lines[n]
                val start = valueStart(line) ?: error("no value in line $n")
                val separator = if (start == line.length && line.endsWith(':')) " " else ""
                lines[n] = line.substring(0, start) + separator + parts[2]
            }
        }
        return lines.joinToString("\n")
    }

    private fun valueStart(line: String): Int? {
        val colon = line.indexOf(": ")
        if (colon >= 0) return colon + 2
        if (line.endsWith(':')) return line.length
        val trimmed = line.trimStart()
        return if (trimmed.startsWith("- ")) line.length - trimmed.length + 2 else null
    }

    private fun jsonString(json: String): String =
        FACTORY.createParser(json).use {
            it.nextToken()
            it.text
        }

    private companion object {
        val FACTORY = JsonFactory()
    }
}
