package io.github.charminggroot.moldette.config

import io.github.charminggroot.moldette.core.templateFields
import io.github.charminggroot.moldette.mapper.hasYearWithoutCentury

private class Mapped(
    val section: MapperSection,
    val schemaIndex: Int,
    val entry: SchemaEntry,
)

internal fun checkSections(config: Config): Report {
    val diagnostics = ArrayList<Diagnostic>()
    val outputs = config.parser?.let { parserFieldNames(it, "parser") }
    val mapped =
        config.mapper?.let { section ->
            val i = config.schemas.indexOfFirst { it.name == section.schema.name && it.version == section.schema.version }
            if (i < 0) null else Mapped(section, i, config.schemas[i])
        }
    if (mapped != null) fieldsWithoutRules(mapped, outputs, diagnostics)
    if (outputs != null && mapped != null) unreadFields(mapped, outputs, diagnostics)
    if (mapped != null) ruleTargetsAndSources(mapped, outputs, diagnostics)
    if (config.parser != null && mapped != null) listSources(mapped, listFieldNames(config.parser), diagnostics)
    val mapper = config.mapper
    if (mapper != null) timestampFormats(mapper, diagnostics)
    val resp = config.resp
    if (mapper != null && resp != null && mapper.schema != resp.schema) {
        diagnostics.add(
            Diagnostic(
                DiagnosticKind.SchemaMismatch(mapper.schema.name, mapper.schema.version),
                "resp.schema",
                resp.schema.position,
            ),
        )
    }
    return Report(diagnostics)
}

private fun outputsContain(
    outputs: List<Declared>,
    name: String,
): Boolean = outputs.any { it.name == name }

private fun hasRule(
    section: MapperSection,
    name: String,
): Boolean = section.rules.any { it.target == name }

private fun fieldsPath(schemaIndex: Int): String = keyPath(indexPath("schemas", schemaIndex), "fields")

private fun fieldsWithoutRules(
    mapped: Mapped,
    outputs: List<Declared>?,
    diagnostics: MutableList<Diagnostic>,
) {
    val section = mapped.section
    mapped.entry.fields.forEachIndexed { k, field ->
        if (hasRule(section, field.name)) return@forEachIndexed
        val produced = outputs?.let { outputsContain(it, field.name) }
        val explicit = section.isExplicitRules
        val kind =
            when {
                field.isDeprecated && !explicit && produced == true -> DiagnosticKind.DeprecatedField(field.name)
                field.isDeprecated -> return@forEachIndexed
                (explicit || produced == false) && field.isRequired -> DiagnosticKind.AbsentRequiredField(field.name)
                !explicit && produced == false -> DiagnosticKind.AbsentField(field.name)
                else -> return@forEachIndexed
            }
        diagnostics.add(Diagnostic(kind, indexPath(fieldsPath(mapped.schemaIndex), k), field.position))
    }
}

private fun unreadFields(
    mapped: Mapped,
    outputs: List<Declared>,
    diagnostics: MutableList<Diagnostic>,
) {
    val section = mapped.section
    val read = HashSet<String>()
    section.rules.forEachIndexed { i, rule -> ruleSources(rule, i).mapTo(read) { it.name } }
    if (!section.isExplicitRules) {
        mapped.entry.fields.filter { !hasRule(section, it.name) }.mapTo(read) { it.name }
    }
    for ((name, path, position) in outputs) {
        if (name !in read) diagnostics.add(Diagnostic(DiagnosticKind.UnreadField(name), path, position))
    }
}

private fun ruleTargetsAndSources(
    mapped: Mapped,
    outputs: List<Declared>?,
    diagnostics: MutableList<Diagnostic>,
) {
    mapped.section.rules.forEachIndexed { i, rule ->
        if (mapped.entry.fields.any { it.name == rule.target && it.isDeprecated }) {
            diagnostics.add(
                Diagnostic(
                    DiagnosticKind.DeprecatedField(rule.target),
                    keyPath(indexPath("mapper.rules", i), "target"),
                    rule.targetPosition,
                ),
            )
        }
        if (outputs == null) return@forEachIndexed
        for ((name, path, position) in ruleSources(rule, i)) {
            if (!outputsContain(outputs, name)) {
                diagnostics.add(Diagnostic(DiagnosticKind.UnknownSourceField(name), path, position))
            }
        }
    }
}

private fun listSources(
    mapped: Mapped,
    lists: List<String>,
    diagnostics: MutableList<Diagnostic>,
) {
    val section = mapped.section
    val entry = mapped.entry
    entry.fields.forEachIndexed { k, field ->
        val ofField: List<Int?> = section.rules.indices.filter { section.rules[it].target == field.name }
        val indexes = if (ofField.isEmpty() && !section.isExplicitRules) listOf(null) else ofField
        for (index in indexes) {
            val rule = index?.let { section.rules[it] }
            val sources =
                if (rule != null) {
                    ruleSources(rule, index)
                } else {
                    listOf(Declared(field.name, indexPath(fieldsPath(mapped.schemaIndex), k), field.position))
                }
            val splits = rule != null && rule.via.any { it is OpEntry.Split && it.index == null }
            val template = index?.let { keyPath(indexPath("mapper.rules", it), "template") }
            val conditions = if (rule != null) ruleConditions(rule, index).toMap() else emptyMap()
            for ((source, path, position) in sources) {
                if (source !in lists) continue
                val kind =
                    when {
                        path in conditions ->
                            if (conditions.getValue(path).test is TestEntry.Exists) {
                                continue
                            } else {
                                DiagnosticKind.ListSourceInCondition(field.name, source)
                            }
                        path == template -> DiagnosticKind.ListSourceInTemplate(field.name, source)
                        !entry.fields.any { it.name == field.name && it.isList } ->
                            DiagnosticKind.ListSourceOfScalarField(field.name, source)
                        splits -> DiagnosticKind.SplitOfListSource(field.name, source)
                        else -> continue
                    }
                diagnostics.add(Diagnostic(kind, path, position))
            }
        }
    }
}

private fun timestampFormats(
    section: MapperSection,
    diagnostics: MutableList<Diagnostic>,
) {
    section.rules.forEachIndexed { i, rule ->
        val rulePath = indexPath("mapper.rules", i)
        for ((path, test) in rule.condition?.let { conditionTests(it, keyPath(rulePath, "when")) }.orEmpty()) {
            opFormats(test.via, keyPath(path, "via"), diagnostics)
        }
        opFormats(rule.via, keyPath(rulePath, "via"), diagnostics)
    }
}

private fun opFormats(
    via: List<OpEntry>,
    viaPath: String,
    diagnostics: MutableList<Diagnostic>,
) {
    via.forEachIndexed { j, op ->
        if (op !is OpEntry.Timestamp) return@forEachIndexed
        val formatsPath = keyPath(indexPath(viaPath, j), "timestamp.formats")
        op.formats.forEachIndexed { k, format ->
            if (hasYearWithoutCentury(format)) {
                diagnostics.add(Diagnostic(DiagnosticKind.YearWithoutCentury(format), indexPath(formatsPath, k), null))
            }
        }
    }
}

private fun ruleSources(
    rule: RuleEntry,
    index: Int,
): List<Declared> {
    val rulePath = indexPath("mapper.rules", index)
    val sources =
        when (val source = rule.source) {
            is SourceEntry.From -> mutableListOf(Declared(source.name, keyPath(rulePath, "from"), rule.sourcePositions.getOrNull(0)))
            is SourceEntry.Coalesce -> {
                val coalescePath = keyPath(rulePath, "coalesce")
                source.names.mapIndexedTo(ArrayList()) { j, name ->
                    Declared(name, indexPath(coalescePath, j), rule.sourcePositions.getOrNull(j))
                }
            }
            is SourceEntry.Constant -> mutableListOf()
            is SourceEntry.Template -> {
                val path = keyPath(rulePath, "template")
                (templateFields(source.template) ?: emptyList()).mapTo(ArrayList()) {
                    Declared(it, path, rule.sourcePositions.getOrNull(0))
                }
            }
        }
    rule.fallback?.let { sources.add(Declared(it, keyPath(rulePath, "fallback"), rule.fallbackPosition)) }
    ruleConditions(rule, index).mapTo(sources) { (path, test) -> Declared(test.field, path, test.fieldPosition) }
    return sources
}

/** The tests in the `when` of a rule, each with the path of its field. */
private fun ruleConditions(
    rule: RuleEntry,
    index: Int,
): List<Pair<String, ConditionEntry.Test>> {
    val path = keyPath(indexPath("mapper.rules", index), "when")
    return rule.condition?.let { conditionTests(it, path) }.orEmpty().map { (at, test) -> keyPath(at, "field") to test }
}
