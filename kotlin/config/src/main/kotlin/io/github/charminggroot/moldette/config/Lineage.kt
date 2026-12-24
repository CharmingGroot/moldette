package io.github.charminggroot.moldette.config

import io.github.charminggroot.moldette.core.templateFields

/**
 * Where each field of the mapper's output schema comes from, computed from
 * the configuration model when the specs are built (#4, #14).
 */
@ConsistentCopyVisibility
public data class Lineage internal constructor(
    public val schema: String,
    public val version: Long,
    /** The classifiers of the mapper section in declared order (#320). */
    public val classifiers: List<LineageClassifier>,
    /**
     * Fields in output schema order. A field with several rules has one entry
     * for each, in the order they are tried (#309).
     */
    public val fields: List<LineageField>,
) {
    /** The first entry of the field `name`. */
    public fun field(name: String): LineageField? = fields.find { it.name == name }
}

/**
 * The fields a classifier gives, the parser fields it reads for its text in
 * the order they are tried, the names of the ops applied to it and the parser
 * fields the conditions of its rules test (#320).
 */
@ConsistentCopyVisibility
public data class LineageClassifier internal constructor(
    public val fields: List<String>,
    public val source: LineageSource,
    public val reads: List<LineageRead>,
    public val ops: List<String>,
    /** Each field once, in the order the rules test them. */
    public val tested: List<LineageRead>,
)

/**
 * The source of one output field, the parser fields it reads in the order
 * they are tried and the names of the ops applied to each of them, for one
 * rule of the field.
 */
@ConsistentCopyVisibility
public data class LineageField internal constructor(
    public val name: String,
    public val source: LineageSource,
    /**
     * The fields of `from`, `coalesce`, `template` or the `candidates`, or the
     * field of the same name, followed by the `fallback`.
     */
    public val reads: List<LineageRead>,
    /** The op names of `via`, which the build checks against the names the ops report. */
    public val ops: List<String>,
    /** The value taken when none of the reads finds text (#95). */
    public val default: String?,
    /** The condition under which the rule applies (#309). */
    public val condition: LineageCondition?,
)

/** The condition of a rule: a test on a parser field, or `all` or `any` with the conditions they hold (#309, #318). */
public sealed interface LineageCondition {
    @ConsistentCopyVisibility
    public data class Test internal constructor(
        public val field: String,
        /** The names of the ops applied to the text of the field. */
        public val ops: List<String>,
        public val test: TestEntry,
        /** The classifier that gives the field, as [LineageRead.classifier] gives it. */
        public val classifier: Int?,
        /** The paths that lead from the raw record to the field, as [LineageRead.origin] gives them. */
        public val origin: List<LineagePath>,
    ) : LineageCondition

    @ConsistentCopyVisibility
    public data class All internal constructor(
        public val conditions: List<LineageCondition>,
    ) : LineageCondition

    @ConsistentCopyVisibility
    public data class Any internal constructor(
        public val conditions: List<LineageCondition>,
    ) : LineageCondition
}

/** How an output field takes its value. */
public sealed interface LineageSource {
    public data object From : LineageSource

    public data object Coalesce : LineageSource

    /** The value of `constant`, which reads no record. */
    @ConsistentCopyVisibility
    public data class Constant internal constructor(
        public val value: String,
    ) : LineageSource

    /** The value of `template`, which reads the parser fields it names (#209). */
    @ConsistentCopyVisibility
    public data class Template internal constructor(
        public val template: String,
    ) : LineageSource

    /** The `candidates` in the order they are tried (#331). */
    @ConsistentCopyVisibility
    public data class Candidates internal constructor(
        public val candidates: List<LineageCandidate>,
    ) : LineageSource

    /** No rule, so the parser field of the same name is read. */
    public data object SameName : LineageSource

    /** No rule and `explicit_rules`, so the field is always absent. */
    public data object Absent : LineageSource
}

/**
 * One of the `candidates` of a rule: its source, the parser fields it reads and
 * the names of its own ops, which run before those of the rule (#331).
 */
@ConsistentCopyVisibility
public data class LineageCandidate internal constructor(
    public val source: LineageSource,
    public val reads: List<LineageRead>,
    public val ops: List<String>,
)

/** One field read for an output field or a classifier. */
@ConsistentCopyVisibility
public data class LineageRead internal constructor(
    public val field: String,
    public val isFallback: Boolean,
    /**
     * The position in [Lineage.classifiers] of the classifier that gives the
     * field, or `null` for a field of the parser (#320).
     */
    public val classifier: Int?,
    /**
     * The paths that lead from the raw record to the field: the path of
     * each enclosing body, then the field path. Empty when a classifier gives
     * the field, and when the parser section is absent or declares no such
     * field.
     */
    public val origin: List<LineagePath>,
)

/** A path in the notation of one parser format. */
@ConsistentCopyVisibility
public data class LineagePath internal constructor(
    /** `json`, `delimited`, `regex`, `kv` or the name of a caller-defined format. */
    public val format: String,
    /**
     * A JSON Pointer, column index, capture group name, key or
     * caller-defined path, as written in the configuration.
     */
    public val path: String,
)

private class Origin(
    val classifier: Int?,
    val paths: List<LineagePath>,
)

internal fun lineageOf(config: Config): Lineage? {
    val section = config.mapper ?: return null
    val schema = config.schemas.find { it.name == section.schema.name && it.version == section.schema.version } ?: return null
    val parsed = config.parser?.let { parserOrigins(it, emptyList()) } ?: emptyList()
    val origins =
        section.classifiers.withIndex().flatMap { (i, entry) -> entry.fields.map { it to Origin(i, emptyList()) } } + parsed
    val fields =
        schema.fields.flatMap { field ->
            val ofField = section.rules.filter { it.target == field.name }
            when {
                ofField.isNotEmpty() -> ofField.map { ruleLineage(it, origins) }
                section.isExplicitRules -> listOf(LineageField(field.name, LineageSource.Absent, emptyList(), emptyList(), null, null))
                else -> {
                    val reads = listOf(read(field.name, false, origins))
                    listOf(LineageField(field.name, LineageSource.SameName, reads, emptyList(), null, null))
                }
            }
        }
    return Lineage(schema.name, schema.version, section.classifiers.map { classifierLineage(it, parsed) }.readOnly(), fields.readOnly())
}

private fun parserOrigins(
    section: ParserSection,
    enclosing: List<LineagePath>,
): List<Pair<String, Origin>> {
    val format = formatName(section.format)
    val origin = { path: String -> enclosing + LineagePath(format, path) }
    val origins = section.fields.mapTo(ArrayList()) { (name, path) -> name to Origin(null, origin(path)) }
    for (body in section.bodies) origins.addAll(parserOrigins(body.parser, origin(body.path)))
    return origins
}

/** The source and the fields it reads. */
private fun sourceLineage(
    entry: SourceEntry,
    origins: List<Pair<String, Origin>>,
): Pair<LineageSource, List<LineageRead>> {
    val (source, names) =
        when (entry) {
            is SourceEntry.From -> LineageSource.From to listOf(entry.name)
            is SourceEntry.Coalesce -> LineageSource.Coalesce to entry.names
            is SourceEntry.Constant -> LineageSource.Constant(entry.value) to emptyList()
            is SourceEntry.Template -> LineageSource.Template(entry.template) to (templateFields(entry.template) ?: emptyList()).distinct()
            is SourceEntry.Candidates -> {
                val candidates =
                    entry.candidates.map { candidate ->
                        val (source, reads) = sourceLineage(candidate.source, origins)
                        LineageCandidate(source, reads.readOnly(), candidate.via.map(::opName).readOnly())
                    }
                return LineageSource.Candidates(candidates.readOnly()) to candidates.flatMap { it.reads }
            }
        }
    return source to names.map { read(it, false, origins) }
}

private fun classifierLineage(
    entry: ClassifierEntry,
    parsed: List<Pair<String, Origin>>,
): LineageClassifier {
    val (source, reads) = sourceLineage(entry.source, parsed)
    val tested =
        entry.rules
            .mapNotNull { it.condition }
            .flatMap { conditionTests(it, "") }
            .map { (_, test) -> test.field }
            .distinct()
            .map { read(it, false, parsed) }
    return LineageClassifier(entry.fields, source, reads.readOnly(), entry.via.map(::opName).readOnly(), tested.readOnly())
}

private fun ruleLineage(
    rule: RuleEntry,
    origins: List<Pair<String, Origin>>,
): LineageField {
    val (source, primary) = sourceLineage(rule.source, origins)
    val reads = primary + listOfNotNull(rule.fallback).map { read(it, true, origins) }
    val condition = rule.condition?.let { condition(it, origins) }
    return LineageField(rule.target, source, reads.readOnly(), rule.via.map(::opName).readOnly(), rule.default, condition)
}

private fun condition(
    entry: ConditionEntry,
    origins: List<Pair<String, Origin>>,
): LineageCondition =
    when (entry) {
        is ConditionEntry.Test -> {
            val origin = origin(entry.field, origins)
            LineageCondition.Test(entry.field, entry.via.map(::opName).readOnly(), entry.test, origin?.classifier, origin?.paths.orEmpty().readOnly())
        }
        is ConditionEntry.All -> LineageCondition.All(entry.conditions.map { condition(it, origins) }.readOnly())
        is ConditionEntry.Any -> LineageCondition.Any(entry.conditions.map { condition(it, origins) }.readOnly())
    }

private fun read(
    field: String,
    fallback: Boolean,
    origins: List<Pair<String, Origin>>,
): LineageRead {
    val origin = origin(field, origins)
    return LineageRead(field, fallback, origin?.classifier, origin?.paths.orEmpty().readOnly())
}

private fun origin(
    field: String,
    origins: List<Pair<String, Origin>>,
): Origin? = origins.find { it.first == field }?.second

private fun formatName(format: FormatEntry): String =
    when (format) {
        FormatEntry.Json -> "json"
        is FormatEntry.Delimited -> "delimited"
        is FormatEntry.Regex -> "regex"
        is FormatEntry.Kv -> "kv"
        FormatEntry.Text -> "text"
        is FormatEntry.Custom -> format.name
    }

private fun opName(op: OpEntry): String =
    when (op) {
        OpEntry.Trim -> "trim"
        is OpEntry.Split -> "split"
        is OpEntry.Extract -> "extract"
        is OpEntry.Replace -> "replace"
        is OpEntry.Lookup -> "lookup"
        is OpEntry.Timestamp -> "timestamp"
        is OpEntry.Classify -> "classify"
        OpEntry.EmptyAsNone -> "empty_as_none"
        OpEntry.Lowercase -> "lowercase"
        OpEntry.Uppercase -> "uppercase"
        is OpEntry.Custom -> op.name
    }
