package io.github.charminggroot.moldette.config

import io.github.charminggroot.moldette.core.Field
import io.github.charminggroot.moldette.core.OutputSchema
import io.github.charminggroot.moldette.core.SpecException
import io.github.charminggroot.moldette.mapper.Candidate
import io.github.charminggroot.moldette.mapper.Classifier
import io.github.charminggroot.moldette.mapper.ClassifierRule
import io.github.charminggroot.moldette.mapper.Condition
import io.github.charminggroot.moldette.mapper.MapperSpec
import io.github.charminggroot.moldette.mapper.Ops
import io.github.charminggroot.moldette.mapper.Rule
import io.github.charminggroot.moldette.mapper.TimestampDefaults
import io.github.charminggroot.moldette.mapper.Unmatched
import io.github.charminggroot.moldette.parser.Format
import io.github.charminggroot.moldette.parser.ParserSpec
import io.github.charminggroot.moldette.resp.RespSpec

/**
 * The specs built from a [Config]: every schema of `schemas`, and the spec
 * of each layer section present. Immutable once built; callers share it and
 * replace the reference to apply a new configuration (#8).
 */
public class Specs internal constructor(
    /**
     * Identifies the configuration: equal [Config] values, read from YAML or
     * JSON, give the same `sha256:` digest as the Rust implementation, and
     * different values give different digests.
     */
    public val digest: String,
    schemas: List<OutputSchema>,
    public val parser: ParserSpec?,
    public val mapper: MapperSpec?,
    public val resp: RespSpec?,
    /** The report of [Config.check], which holds warnings only because [Config.build] fails on an error. */
    public val report: Report,
    /** The lineage of the mapper's output schema, or `null` without a mapper section. */
    public val lineage: Lineage?,
) {
    public val schemas: List<OutputSchema> = schemas.readOnly()

    override fun toString(): String = "Specs(digest=$digest)"
}

internal fun buildSpecs(
    config: Config,
    registry: Registry,
): Specs {
    val schemas = outputSchemas(config.schemas)
    val parser = config.parser?.let { parserSpec(it, "parser", registry, config.limits) }
    val mapper = config.mapper?.let { mapperSpec(it, schemas, registry, config.limits) }
    val resp = config.resp?.let { respSpec(it, schemas) }
    val report = config.check()
    report.firstError()?.let { throw LoadException.fromDiagnostic(it) }
    return Specs(digest(config), schemas, parser, mapper, resp, report, config.lineage())
}

private fun specError(
    error: SpecException,
    path: String,
): LoadException = LoadException(LoadErrorKind.Spec(error), path, null)

private fun outputSchemas(entries: List<SchemaEntry>): List<OutputSchema> {
    val schemas = ArrayList<OutputSchema>(entries.size)
    entries.forEachIndexed { i, entry ->
        val path = indexPath("schemas", i)
        if (schemas.any { it.name == entry.name && it.version == entry.version }) {
            throw LoadException(LoadErrorKind.DuplicateSchema(entry.name, entry.version), path, entry.position)
        }
        val builder = OutputSchema.builder(entry.name, entry.version)
        entry.fields.forEach { builder.field(outputField(it)) }
        val schema =
            try {
                builder.build()
            } catch (err: SpecException) {
                val fieldsPath = keyPath(path, "fields")
                val names = entry.fields.mapIndexed { k, field -> field.name to keyPath(indexPath(fieldsPath, k), "name") }
                val located = nameErrorPath(err, names) ?: fieldErrorPath(err, entry.fields, fieldsPath) ?: path
                throw specError(err, located)
            }
        schemas.add(schema)
    }
    return schemas
}

private fun outputField(entry: FieldEntry): Field {
    var field = Field(entry.name, entry.type)
    if (entry.isList) field = field.list()
    entry.maxItems?.let { field = field.maxItems(it) }
    if (entry.isRequired) field = field.required()
    if (entry.isDeprecated) field = field.deprecated()
    return field
}

private fun fieldErrorPath(
    err: SpecException,
    fields: List<FieldEntry>,
    fieldsPath: String,
): String? {
    val (k, key) =
        when {
            err is SpecException.InvalidFieldName -> fields.indexOfFirst { it.name == err.name } to "name"
            err is SpecException.InvalidArgument && err.name == "max_items" ->
                fields.indexOfFirst { it.maxItems?.toString() == err.value } to "max_items"
            else -> return null
        }
    if (k < 0) return null
    return keyPath(indexPath(fieldsPath, k), key)
}

private fun nameErrorPath(
    err: SpecException,
    names: List<Pair<String, String>>,
): String? {
    val (target, occurrence) =
        when (err) {
            is SpecException.EmptyFieldName -> "" to 0
            is SpecException.DuplicateField -> err.name to 1
            else -> return null
        }
    return names.filter { it.first == target }.getOrNull(occurrence)?.second
}

private fun resolve(
    reference: SchemaRef,
    path: String,
    schemas: List<OutputSchema>,
): OutputSchema =
    schemas.find { it.name == reference.name && it.version == reference.version }
        ?: throw LoadException(LoadErrorKind.UnknownSchema(reference.name, reference.version), path, reference.position)

private fun parserSpec(
    section: ParserSection,
    path: String,
    registry: Registry,
    limits: LimitsSection?,
): ParserSpec {
    val format =
        when (val entry = section.format) {
            FormatEntry.Json -> Format.Json
            is FormatEntry.Delimited -> Format.Delimited(entry.delimiter)
            is FormatEntry.Regex -> Format.Regex(entry.pattern)
            is FormatEntry.Kv -> Format.Kv(entry.pairDelimiter, entry.keyValueDelimiter)
            FormatEntry.Text -> Format.Text
            is FormatEntry.Custom -> registry.buildFormat(entry.name, entry.arguments)
        }
    val builder = ParserSpec.builder(format)
    for ((name, fieldPath) in section.fields) builder.field(name, fieldPath)
    section.bodies.forEachIndexed { i, body -> builder.body(body.path, parserSpec(body.parser, bodyPath(path, i), registry, limits)) }
    if (section.isEmptyAsNone) builder.emptyAsNone()
    if (section.noneValues.isNotEmpty()) builder.noneValues(section.noneValues)
    if (section.ignored.isNotEmpty()) builder.ignored(section.ignored)
    if (section.columns.isNotEmpty()) builder.columns(section.columns)
    if (section.hasHeader) builder.header()
    builder.valueEnd(section.valueEnd)
    limits?.backtrackSteps?.let(builder::backtrackSteps)
    limits?.regexSize()?.let(builder::regexSizeLimit)
    return try {
        builder.build()
    } catch (err: SpecException) {
        throw LoadException(LoadErrorKind.Spec(err), parserErrorPath(section, path, err), null, pathHint(section, err))
    }
}

private fun pathHint(
    section: ParserSection,
    err: SpecException,
): String? {
    if (err !is SpecException.InvalidPath) return null
    return when (section.format) {
        FormatEntry.Json -> "a path is a JSON Pointer, such as `/id`".takeUnless { err.path.startsWith("/") }
        is FormatEntry.Delimited ->
            if (section.columns.isEmpty()) {
                "a path is the number of a column, counted from `0`, or a name with `columns`"
            } else {
                "a path is one of the names in `columns`"
            }
        is FormatEntry.Regex -> "a path is the name of a group in the pattern"
        FormatEntry.Text -> "the only path is `text`"
        else -> null
    }
}

private fun parserErrorPath(
    section: ParserSection,
    path: String,
    err: SpecException,
): String {
    val located =
        when (err) {
            is SpecException.InvalidPath ->
                section.fields.find { it.second == err.path }?.let { keyPath(keyPath(path, "fields"), it.first) }
                    ?: section.bodies
                        .indexOfFirst { it.path == err.path }
                        .takeIf { it >= 0 }
                        ?.let { keyPath(bodyPath(path, it), "path") }
                    ?: section.ignored
                        .indexOf(err.path)
                        .takeIf { it >= 0 }
                        ?.let { indexPath(keyPath(path, "ignored"), it) }
            is SpecException.InvalidArgument -> keyPath(path, err.name)
            is SpecException.InvalidPattern -> keyPath(path, err.name)
            else -> nameErrorPath(err, parserFieldNames(section, path).map { it.name to it.path })
        }
    return located ?: path
}

private fun mapperSpec(
    section: MapperSection,
    schemas: List<OutputSchema>,
    registry: Registry,
    limits: LimitsSection?,
): MapperSpec {
    val schema = resolve(section.schema, "mapper.schema", schemas)
    val builder = MapperSpec.builder(schema)
    for (entry in section.classifiers) builder.classifier(classifier(entry, registry))
    for (entry in section.rules) builder.rule(rule(entry, registry))
    if (section.isExplicitRules) builder.explicitRules()
    limits?.backtrackSteps?.let(builder::backtrackSteps)
    limits?.regexSize()?.let(builder::regexSizeLimit)
    return try {
        builder.build()
    } catch (err: SpecException) {
        throw specError(err, classifierErrorPath(section.classifiers, err) ?: ruleErrorPath(section.rules, schema, err))
    }
}

private fun classifier(
    entry: ClassifierEntry,
    registry: Registry,
): Classifier {
    var classifier =
        when (val source = entry.source) {
            is SourceEntry.From -> Classifier(source.name, entry.fields)
            is SourceEntry.Coalesce -> Classifier.coalesce(source.names, entry.fields)
            is SourceEntry.Template -> Classifier.template(source.template, entry.fields)
            is SourceEntry.Constant, is SourceEntry.Candidates -> error("a classifier is read without them")
        }
    classifier = classifier.withOps(ops(entry.via, registry))
    for (item in entry.rules) {
        val condition = item.condition?.let { condition(it, registry) }
        var rule =
            when {
                item.pattern == null -> ClassifierRule.withoutPattern(checkNotNull(condition))
                condition == null -> ClassifierRule(item.pattern)
                else -> ClassifierRule(item.pattern).`when`(condition)
            }
        for ((field, value) in item.values) rule = rule.value(field, value)
        classifier = classifier.rule(rule)
    }
    for ((field, value) in entry.default) classifier = classifier.default(field, value)
    return classifier
}

private fun rule(
    entry: RuleEntry,
    registry: Registry,
): Rule {
    var rule =
        when (val source = entry.source) {
            is SourceEntry.From -> Rule(entry.target, source.name)
            is SourceEntry.Coalesce -> Rule.coalesce(entry.target, source.names)
            is SourceEntry.Constant -> Rule.constant(entry.target, source.value)
            is SourceEntry.Template -> Rule.template(entry.target, source.template)
            is SourceEntry.Candidates -> Rule.candidates(entry.target, source.candidates.map { candidate(it, registry) })
        }
    entry.fallback?.let { rule = rule.fallback(it) }
    entry.default?.let { rule = rule.default(it) }
    entry.condition?.let { rule = rule.`when`(condition(it, registry)) }
    return rule.withOps(ops(entry.via, registry))
}

private fun candidate(
    entry: CandidateEntry,
    registry: Registry,
): Candidate {
    val candidate =
        when (val source = entry.source) {
            is SourceEntry.From -> Candidate(source.name)
            is SourceEntry.Template -> Candidate.template(source.template)
            else -> error("a candidate is read with `from` or `template`")
        }
    return candidate.withOps(ops(entry.via, registry))
}

private fun ops(
    entries: List<OpEntry>,
    registry: Registry,
): Ops {
    var ops = Ops()
    for (op in entries) {
        ops =
            when (op) {
                OpEntry.Trim -> ops.trim()
                is OpEntry.Split -> if (op.index != null) ops.split(op.separator, op.index) else ops.splitAll(op.separator)
                is OpEntry.Extract -> ops.extract(op.pattern)
                is OpEntry.Replace -> ops.replace(op.pattern, op.with)
                is OpEntry.Lookup -> {
                    val unmatched =
                        when {
                            op.default != null -> Unmatched.Value(op.default)
                            op.isKeepUnmatched -> Unmatched.Keep
                            else -> Unmatched.Absent
                        }
                    ops.lookupWith(op.table, unmatched)
                }
                is OpEntry.Timestamp -> {
                    var defaults = TimestampDefaults()
                    op.year?.let { defaults = defaults.year(it) }
                    op.offset?.let { defaults = defaults.offset(it) }
                    op.timeZone?.let { defaults = defaults.timeZone(it) }
                    ops.timestampWith(op.formats, defaults)
                }
                is OpEntry.Classify -> if (op.default == null) ops.classify(op.rules) else ops.classifyWith(op.rules, op.default)
                OpEntry.EmptyAsNone -> ops.emptyAsNone()
                OpEntry.Lowercase -> ops.lowercase()
                OpEntry.Uppercase -> ops.uppercase()
                is OpEntry.Custom -> ops.via(registry.buildOp(op.name, op.arguments))
            }
    }
    return ops
}

private fun condition(
    entry: ConditionEntry,
    registry: Registry,
): Condition {
    val field =
        when (entry) {
            is ConditionEntry.Test -> entry.field
            is ConditionEntry.All -> return Condition.all(entry.conditions.map { condition(it, registry) })
            is ConditionEntry.Any -> return Condition.any(entry.conditions.map { condition(it, registry) })
        }
    val condition =
        when (val test = entry.test) {
            is TestEntry.Equals -> Condition.equals(field, test.text)
            is TestEntry.In -> Condition.oneOf(field, test.texts)
            is TestEntry.Matches -> Condition.matches(field, test.pattern)
            is TestEntry.Exists -> return if (test.isExpected) Condition.exists(field) else Condition.absent(field)
            is TestEntry.Compare -> Condition.compare(field, test.comparison, test.number)
        }
    return condition.withOps(ops(entry.via, registry))
}

/** The path in `when` of the first part that the argument `name` of an error can stand for. */
private fun conditionPath(
    entry: ConditionEntry,
    name: String,
    value: String,
    path: String,
): String? {
    fun list(
        key: String,
        conditions: List<ConditionEntry>,
    ): String? {
        val listPath = keyPath(path, key)
        if (conditions.isEmpty() && name == "when.$key") return listPath
        return conditions.withIndex().firstNotNullOfOrNull { (i, condition) ->
            conditionPath(condition, name, value, indexPath(listPath, i))
        }
    }
    return when (entry) {
        is ConditionEntry.All -> list("all", entry.conditions)
        is ConditionEntry.Any -> list("any", entry.conditions)
        is ConditionEntry.Test -> {
            val test = entry.test
            val argument =
                opPath(entry.via, name, value)
                    ?: "in".takeIf { test is TestEntry.In && test.texts.isEmpty() && name == "when.in" }
                    ?: "matches".takeIf { test is TestEntry.Matches && test.pattern == value && name == "when.matches" }
            argument?.let { keyPath(path, it) }
        }
    }
}

/** The path of the first part of a classifier that `err` can stand for. */
private fun classifierErrorPath(
    classifiers: List<ClassifierEntry>,
    err: SpecException,
): String? {
    val (name, value) =
        when (err) {
            is SpecException.InvalidArgument -> err.name to err.value
            is SpecException.InvalidPattern -> err.name to err.pattern
            else -> {
                val names =
                    classifiers.withIndex().flatMap { (i, entry) ->
                        val fieldsPath = keyPath(indexPath("mapper.classifiers", i), "fields")
                        entry.fields.mapIndexed { j, name -> name to indexPath(fieldsPath, j) }
                    }
                return nameErrorPath(err, names)
            }
        }
    return classifiers.withIndex().firstNotNullOfOrNull { (i, entry) ->
        classifierArgumentPath(entry, name, value)?.let { keyPath(indexPath("mapper.classifiers", i), it) }
    }
}

private fun classifierArgumentPath(
    entry: ClassifierEntry,
    name: String,
    value: String,
): String? {
    val source = entry.source
    when {
        name == "coalesce.from" && source is SourceEntry.Coalesce && source.names.isEmpty() -> return "coalesce"
        name == "template" && source is SourceEntry.Template && source.template == value -> return "template"
        name == "classifier.fields" && entry.fields.isEmpty() -> return "fields"
        name == "classifier.rules" && entry.rules.isEmpty() -> return "rules"
    }
    opPath(entry.via, name, value)?.let { return it }
    return entry.rules.withIndex().firstNotNullOfOrNull { (i, rule) ->
        val path = indexPath("rules", i)
        if (name == "classifier.pattern" && rule.pattern == value) {
            keyPath(path, "pattern")
        } else {
            rule.condition?.let { conditionPath(it, name, value, keyPath(path, "when")) }
        }
    }
}

private fun ruleErrorPath(
    rules: List<RuleEntry>,
    schema: OutputSchema,
    err: SpecException,
): String {
    fun rulePath(
        i: Int,
        suffix: String,
    ): String = keyPath(indexPath("mapper.rules", i), suffix)

    fun ofTarget(target: String): List<Int> = rules.indices.filter { rules[it].target == target }

    val located =
        when (err) {
            is SpecException.UnknownField -> ofTarget(err.name).firstOrNull()?.let { rulePath(it, "target") }
            is SpecException.DuplicateRule ->
                ofTarget(err.name)
                    .dropWhile { rules[it].condition != null }
                    .getOrNull(1)
                    ?.let { rulePath(it, "target") }
            is SpecException.InvalidArgument ->
                rulesInSchemaOrder(rules, schema).firstNotNullOfOrNull { i ->
                    argumentPath(rules[i], err.name, err.value)?.let { rulePath(i, it) }
                }
            is SpecException.InvalidPattern ->
                rulesInSchemaOrder(rules, schema).firstNotNullOfOrNull { i ->
                    argumentPath(rules[i], err.name, err.pattern)?.let { rulePath(i, it) }
                }
            else -> null
        }
    return located ?: "mapper"
}

private fun rulesInSchemaOrder(
    rules: List<RuleEntry>,
    schema: OutputSchema,
): List<Int> = schema.fields.flatMap { field -> rules.indices.filter { rules[it].target == field.name } }

private fun argumentPath(
    rule: RuleEntry,
    name: String,
    value: String,
): String? {
    if (name == "default") return if (rule.default == value) "default" else null
    val source = rule.source
    if (name == "template" && source is SourceEntry.Template && source.template == value) return "template"
    rule.condition?.let { conditionPath(it, name, value, "when") }?.let { return it }
    if (name == "coalesce.from") {
        return if (source is SourceEntry.Coalesce && source.names.isEmpty()) "coalesce" else null
    }
    if (source is SourceEntry.Candidates) {
        if (name == "candidates" && source.candidates.isEmpty()) return "candidates"
        val own = source.candidates.withIndex().firstNotNullOfOrNull { (i, candidate) -> candidatePath(candidate, i, name, value) }
        if (own != null) return own
    }
    return opPath(rule.via, name, value)
}

private fun candidatePath(
    entry: CandidateEntry,
    index: Int,
    name: String,
    value: String,
): String? {
    val source = entry.source
    val argument =
        if (name == "template" && source is SourceEntry.Template && source.template == value) {
            "template"
        } else {
            opPath(entry.via, name, value)
        }
    return argument?.let { keyPath(indexPath("candidates", index), it) }
}

/** The path of the argument from the `via` that holds it. */
private fun opPath(
    via: List<OpEntry>,
    name: String,
    value: String,
): String? {
    via.forEachIndexed { j, op ->
        val opPath = indexPath("via", j)
        val argument = keyPath(opPath, name)
        val found =
            when {
                op is OpEntry.Split && op.index == null && name == "split.index" -> keyPath(opPath, "split")
                op is OpEntry.Extract && name == "extract.pattern" && op.pattern == value -> argument
                op is OpEntry.Replace && name == "replace.pattern" && op.pattern == value -> argument
                op is OpEntry.Replace && name == "replace.with" && op.with == value -> argument
                op is OpEntry.Timestamp && op.year != null && name == "timestamp.year" && op.year.toString() == value -> argument
                op is OpEntry.Timestamp && op.offset != null && name == "timestamp.offset" && op.offset == value -> argument
                op is OpEntry.Timestamp && op.timeZone != null && name == "timestamp.time_zone" && op.timeZone == value -> argument
                op is OpEntry.Classify && name == "classify.rules" && op.rules.isEmpty() -> keyPath(opPath, "classify.rules")
                op is OpEntry.Classify && name == "classify.pattern" ->
                    op.rules
                        .indexOfFirst { it.first == value }
                        .takeIf { it >= 0 }
                        ?.let { keyPath(indexPath(keyPath(opPath, "classify.rules"), it), "pattern") }
                op is OpEntry.Timestamp && name == "timestamp.formats" ->
                    if (op.formats.isEmpty()) {
                        argument
                    } else {
                        op.formats.indexOf(value).takeIf { it >= 0 }?.let { indexPath(argument, it) }
                    }
                else -> null
            }
        if (found != null) return found
    }
    return null
}

private fun LimitsSection.regexSize(): Long? = regexSizeKib?.let { it shl 10 } ?: regexSizeMib?.let { it shl 20 }

private fun respSpec(
    section: RespSection,
    schemas: List<OutputSchema>,
): RespSpec {
    val builder = RespSpec.builder(resolve(section.schema, "resp.schema", schemas))
    if (section.isStrict) builder.strict()
    return builder.build()
}
