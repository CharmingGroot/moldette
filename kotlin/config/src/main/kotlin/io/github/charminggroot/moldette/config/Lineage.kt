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
    /** Fields in output schema order. */
    public val fields: List<LineageField>,
) {
    public fun field(name: String): LineageField? = fields.find { it.name == name }
}

/**
 * The source of one output field, the parser fields it reads in the order
 * they are tried and the names of the ops applied to each of them.
 */
@ConsistentCopyVisibility
public data class LineageField internal constructor(
    public val name: String,
    public val source: LineageSource,
    /**
     * The fields of `from` or `coalesce`, or the field of the same name,
     * followed by the `fallback`.
     */
    public val reads: List<LineageRead>,
    /** The op names of `via`, which the build checks against the names the ops report. */
    public val ops: List<String>,
    /** The value taken when none of the reads finds text (#95). */
    public val default: String?,
)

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

    /** No rule, so the parser field of the same name is read. */
    public data object SameName : LineageSource

    /** No rule and `explicit_rules`, so the field is always absent. */
    public data object Absent : LineageSource
}

/** One parser field read for an output field. */
@ConsistentCopyVisibility
public data class LineageRead internal constructor(
    public val field: String,
    public val isFallback: Boolean,
    /**
     * The paths that lead from the raw record to the field: the path of
     * each enclosing body, then the field path. Empty when the parser
     * section is absent or declares no such field.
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

internal fun lineageOf(config: Config): Lineage? {
    val section = config.mapper ?: return null
    val schema = config.schemas.find { it.name == section.schema.name && it.version == section.schema.version } ?: return null
    val origins = config.parser?.let { parserOrigins(it, emptyList()) } ?: emptyList()
    val fields =
        schema.fields.map { field ->
            val rule = section.rules.find { it.target == field.name }
            when {
                rule != null -> ruleLineage(rule, origins)
                section.isExplicitRules -> LineageField(field.name, LineageSource.Absent, emptyList(), emptyList(), null)
                else -> LineageField(field.name, LineageSource.SameName, listOf(read(field.name, false, origins)), emptyList(), null)
            }
        }
    return Lineage(schema.name, schema.version, fields.readOnly())
}

private fun parserOrigins(
    section: ParserSection,
    enclosing: List<LineagePath>,
): List<Pair<String, List<LineagePath>>> {
    val format = formatName(section.format)
    val origin = { path: String -> enclosing + LineagePath(format, path) }
    val origins = section.fields.mapTo(ArrayList()) { (name, path) -> name to origin(path) }
    for (body in section.bodies) origins.addAll(parserOrigins(body.parser, origin(body.path)))
    return origins
}

private fun ruleLineage(
    rule: RuleEntry,
    origins: List<Pair<String, List<LineagePath>>>,
): LineageField {
    val (source, primary) =
        when (val entry = rule.source) {
            is SourceEntry.From -> LineageSource.From to listOf(entry.name)
            is SourceEntry.Coalesce -> LineageSource.Coalesce to entry.names
            is SourceEntry.Constant -> LineageSource.Constant(entry.value) to emptyList()
            is SourceEntry.Template -> LineageSource.Template(entry.template) to (templateFields(entry.template) ?: emptyList()).distinct()
        }
    val reads = primary.map { read(it, false, origins) } + listOfNotNull(rule.fallback).map { read(it, true, origins) }
    return LineageField(rule.target, source, reads.readOnly(), rule.via.map(::opName).readOnly(), rule.default)
}

private fun read(
    field: String,
    fallback: Boolean,
    origins: List<Pair<String, List<LineagePath>>>,
): LineageRead = LineageRead(field, fallback, origins.find { it.first == field }?.second?.readOnly() ?: emptyList())

private fun formatName(format: FormatEntry): String =
    when (format) {
        FormatEntry.Json -> "json"
        is FormatEntry.Delimited -> "delimited"
        is FormatEntry.Regex -> "regex"
        is FormatEntry.Kv -> "kv"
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
