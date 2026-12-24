package io.github.charminggroot.moldette.config

import io.github.charminggroot.moldette.core.templateFields
import io.github.charminggroot.moldette.mapper.hasUtcNameWithoutOffset
import io.github.charminggroot.moldette.mapper.hasYearWithoutCentury
import io.github.charminggroot.moldette.regex.RustRegex

private class Mapped(
    val section: MapperSection,
    val schemaIndex: Int,
    val entry: SchemaEntry,
)

internal fun checkSections(config: Config): Report {
    val diagnostics = ArrayList<Diagnostic>()
    val parsed = config.parser?.let { parserFieldNames(it, "parser") }
    // What the rules can read, when it is known.
    val outputs = parsed?.let { it + config.mapper?.let(::classifiedFields).orEmpty() }
    val mapped =
        config.mapper?.let { section ->
            val i = config.schemas.indexOfFirst { it.name == section.schema.name && it.version == section.schema.version }
            if (i < 0) null else Mapped(section, i, config.schemas[i])
        }
    if (mapped != null) fieldsWithoutRules(mapped, outputs, diagnostics)
    if (outputs != null && mapped != null) unreadFields(mapped, outputs, diagnostics)
    if (parsed != null && mapped != null) classifierFieldsAndSources(mapped.section, parsed, diagnostics)
    if (mapped != null) ruleTargetsAndSources(mapped, outputs, diagnostics)
    if (config.parser != null && mapped != null) {
        val lists = listFieldNames(config.parser)
        classifierListSources(mapped.section, lists, diagnostics)
        listSources(mapped, lists, diagnostics)
    }
    val mapper = config.mapper
    if (mapper != null) {
        timestampFormats(mapper, diagnostics)
        hiddenRules(mapper, config.source.root, diagnostics)
    }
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
    classifierSources(section).mapTo(read) { it.name }
    if (!section.isExplicitRules) {
        mapped.entry.fields.filter { !hasRule(section, it.name) }.mapTo(read) { it.name }
    }
    for ((name, path, position) in outputs) {
        if (name !in read) diagnostics.add(Diagnostic(DiagnosticKind.UnreadField(name), path, position))
    }
}

private fun classifierFieldsAndSources(
    section: MapperSection,
    parsed: List<Declared>,
    diagnostics: MutableList<Diagnostic>,
) {
    for ((name, path, position) in classifiedFields(section)) {
        if (outputsContain(parsed, name)) diagnostics.add(Diagnostic(DiagnosticKind.ClassifiedParserField(name), path, position))
    }
    for ((name, path, position) in classifierSources(section)) {
        if (!outputsContain(parsed, name)) diagnostics.add(Diagnostic(DiagnosticKind.UnknownSourceField(name), path, position))
    }
}

private fun classifierListSources(
    section: MapperSection,
    lists: List<String>,
    diagnostics: MutableList<Diagnostic>,
) {
    val presenceTests =
        section.classifiers
            .withIndex()
            .flatMap { (i, classifier) -> classifierConditions(classifier, i) }
            .filter { (_, tested) -> tested.test is TestEntry.Exists }
            .mapTo(HashSet()) { it.first }
    for ((name, path, position) in classifierSources(section)) {
        if (name in lists && path !in presenceTests) {
            diagnostics.add(Diagnostic(DiagnosticKind.ListSourceInClassifier(name), path, position))
        }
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
            val (templates, splitting) =
                if (rule != null) {
                    templatesAndSplittingSources(rule, indexPath("mapper.rules", index))
                } else {
                    emptyList<String>() to emptyList()
                }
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
                        path in templates -> DiagnosticKind.ListSourceInTemplate(field.name, source)
                        !entry.fields.any { it.name == field.name && it.isList } ->
                            DiagnosticKind.ListSourceOfScalarField(field.name, source)
                        path in splitting -> DiagnosticKind.SplitOfListSource(field.name, source)
                        else -> continue
                    }
                diagnostics.add(Diagnostic(kind, path, position))
            }
        }
    }
}

/** The `candidates` of the rule at `path`, each with its key path. */
private fun candidates(
    rule: RuleEntry,
    path: String,
): List<Pair<String, CandidateEntry>> {
    val source = rule.source as? SourceEntry.Candidates ?: return emptyList()
    return source.candidates.mapIndexed { i, candidate -> indexPath(keyPath(path, "candidates"), i) to candidate }
}

/** The key paths of the templates of the rule at `path`, and of the sources whose text it splits into items. */
private fun templatesAndSplittingSources(
    rule: RuleEntry,
    path: String,
): Pair<List<String>, List<String>> {
    fun splits(via: List<OpEntry>): Boolean = via.any { it is OpEntry.Split && it.index == null }
    val ofRule = splits(rule.via)
    val candidates = candidates(rule, path)
    val templates = listOf(keyPath(path, "template")) + candidates.map { (path, _) -> keyPath(path, "template") }
    val splitting =
        if (ofRule) {
            sourceFields(rule.source, emptyList(), path).map { it.path } + keyPath(path, "fallback")
        } else {
            candidates.filter { (_, candidate) -> splits(candidate.via) }.map { (path, _) -> keyPath(path, "from") }
        }
    return templates to splitting
}

/** Each `via` of the mapper section, with its key path. */
private fun vias(section: MapperSection): List<Pair<String, List<OpEntry>>> {
    val vias = ArrayList<Pair<String, List<OpEntry>>>()

    fun ofConditions(
        condition: ConditionEntry?,
        rulePath: String,
    ) = whenTests(condition, rulePath).mapTo(vias) { (path, test) -> keyPath(path, "via") to test.via }
    section.classifiers.forEachIndexed { i, classifier ->
        val path = indexPath("mapper.classifiers", i)
        vias.add(keyPath(path, "via") to classifier.via)
        classifier.rules.forEachIndexed { j, rule -> ofConditions(rule.condition, indexPath(keyPath(path, "rules"), j)) }
    }
    section.rules.forEachIndexed { i, rule ->
        val rulePath = indexPath("mapper.rules", i)
        ofConditions(rule.condition, rulePath)
        candidates(rule, rulePath).mapTo(vias) { (path, candidate) -> keyPath(path, "via") to candidate.via }
        vias.add(keyPath(rulePath, "via") to rule.via)
    }
    return vias
}

private fun timestampFormats(
    section: MapperSection,
    diagnostics: MutableList<Diagnostic>,
) {
    for ((viaPath, via) in vias(section)) {
        via.forEachIndexed { j, op ->
            if (op !is OpEntry.Timestamp) return@forEachIndexed
            val formatsPath = keyPath(indexPath(viaPath, j), "timestamp.formats")
            val isLocal = isLocalTime(op.offset, op.timeZone)
            op.formats.forEachIndexed { k, format ->
                if (hasYearWithoutCentury(format)) {
                    diagnostics.add(Diagnostic(DiagnosticKind.YearWithoutCentury(format), indexPath(formatsPath, k), null))
                }
                if (isLocal && hasUtcNameWithoutOffset(format)) {
                    diagnostics.add(Diagnostic(DiagnosticKind.UtcNameWithoutOffset(format), indexPath(formatsPath, k), null))
                }
            }
        }
    }
}

/** Whether a time whose format reads no offset is read in another offset than UTC. */
private fun isLocalTime(
    offset: String?,
    timeZone: String?,
): Boolean =
    (offset != null && offset !in setOf("+00:00", "-00:00")) ||
        (timeZone != null && timeZone !in setOf("UTC", "Etc/UTC", "GMT", "Etc/GMT"))

/** The classification rules that another rule keeps from applying (#324). */
private fun hiddenRules(
    section: MapperSection,
    root: Node,
    diagnostics: MutableList<Diagnostic>,
) {
    section.classifiers.forEachIndexed { i, classifier ->
        val path = keyPath(indexPath("mapper.classifiers", i), "rules")
        rulesAfterOthers(classifier.rules.map { it.pattern to it.condition }, path, root, diagnostics)
    }
    for ((viaPath, via) in vias(section)) {
        via.forEachIndexed { j, op ->
            if (op !is OpEntry.Classify) return@forEachIndexed
            val path = keyPath(indexPath(viaPath, j), "classify.rules")
            rulesAfterOthers(op.rules.map { (pattern, _) -> pattern to null }, path, root, diagnostics)
        }
    }
}

private fun rulesAfterOthers(
    rules: List<Pair<String?, ConditionEntry?>>,
    rulesPath: String,
    root: Node,
    diagnostics: MutableList<Diagnostic>,
) {
    fun report(
        kind: DiagnosticKind,
        path: String,
    ) = diagnostics.add(Diagnostic(kind, path, positionAt(root, path)))
    val lastWithPattern = rules.indexOfLast { (pattern, _) -> pattern != null }
    val first = HashMap<Pair<String?, ConditionEntry?>, Int>()
    rules.forEachIndexed { i, rule ->
        val (pattern, condition) = rule
        val path = indexPath(rulesPath, i)
        val earlier = listOfNotNull(first[pattern to null], first[rule]).minOrNull()
        if (earlier != null) {
            report(DiagnosticKind.RepeatedRule(indexPath(rulesPath, earlier)), path)
            return@forEachIndexed
        }
        first[rule] = i
        if (pattern != null && condition == null && i < lastWithPattern && RustRegex.matchesEveryText(pattern)) {
            report(DiagnosticKind.RuleForEveryText(pattern), keyPath(path, "pattern"))
            return
        }
    }
}

private fun ruleSources(
    rule: RuleEntry,
    index: Int,
): List<Declared> {
    val rulePath = indexPath("mapper.rules", index)
    val sources = sourceFields(rule.source, rule.sourcePositions, rulePath).toMutableList()
    rule.fallback?.let { sources.add(Declared(it, keyPath(rulePath, "fallback"), rule.fallbackPosition)) }
    ruleConditions(rule, index).mapTo(sources) { (path, test) -> Declared(test.field, path, test.fieldPosition) }
    return sources
}

private fun sourceFields(
    source: SourceEntry,
    positions: List<Position?>,
    path: String,
): List<Declared> =
    when (source) {
        is SourceEntry.From -> listOf(Declared(source.name, keyPath(path, "from"), positions.getOrNull(0)))
        is SourceEntry.Coalesce -> {
            val coalescePath = keyPath(path, "coalesce")
            source.names.mapIndexed { j, name -> Declared(name, indexPath(coalescePath, j), positions.getOrNull(j)) }
        }
        is SourceEntry.Constant -> emptyList()
        is SourceEntry.Template ->
            templateFields(source.template).orEmpty().map { Declared(it, keyPath(path, "template"), positions.getOrNull(0)) }
        is SourceEntry.Candidates ->
            source.candidates.withIndex().flatMap { (i, candidate) ->
                sourceFields(candidate.source, candidate.sourcePositions, indexPath(keyPath(path, "candidates"), i))
            }
    }

/** The tests in the `when` of the rule at `path`, each with the path of its condition. */
private fun whenTests(
    condition: ConditionEntry?,
    path: String,
): List<Pair<String, ConditionEntry.Test>> = condition?.let { conditionTests(it, keyPath(path, "when")) }.orEmpty()

/** The tests in the `when` of a rule, each with the path of its field. */
private fun ruleConditions(
    rule: RuleEntry,
    index: Int,
): List<Pair<String, ConditionEntry.Test>> =
    whenTests(rule.condition, indexPath("mapper.rules", index)).map { (at, test) -> keyPath(at, "field") to test }

/** The fields the classifiers give. */
private fun classifiedFields(section: MapperSection): List<Declared> =
    section.classifiers.withIndex().flatMap { (i, classifier) ->
        val path = keyPath(indexPath("mapper.classifiers", i), "fields")
        classifier.fields.mapIndexed { j, name -> Declared(name, indexPath(path, j), classifier.fieldPositions.getOrNull(j)) }
    }

/** The parser fields the classifiers read. */
private fun classifierSources(section: MapperSection): List<Declared> =
    section.classifiers.withIndex().flatMap { (i, classifier) ->
        sourceFields(classifier.source, classifier.sourcePositions, indexPath("mapper.classifiers", i)) +
            classifierConditions(classifier, i).map { (path, test) -> Declared(test.field, path, test.fieldPosition) }
    }

/** The tests in the rules of a classifier, each with the path of its field. */
private fun classifierConditions(
    classifier: ClassifierEntry,
    index: Int,
): List<Pair<String, ConditionEntry.Test>> {
    val path = keyPath(indexPath("mapper.classifiers", index), "rules")
    return classifier.rules
        .withIndex()
        .flatMap { (i, rule) -> whenTests(rule.condition, indexPath(path, i)) }
        .map { (at, test) -> keyPath(at, "field") to test }
}
