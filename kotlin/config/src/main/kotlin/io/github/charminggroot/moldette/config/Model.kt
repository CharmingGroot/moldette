package io.github.charminggroot.moldette.config

import io.github.charminggroot.moldette.core.Type
import io.github.charminggroot.moldette.mapper.Comparison
import io.github.charminggroot.moldette.parser.ValueEnd
import java.util.Collections

private const val U32_MAX = 4_294_967_295L

/**
 * A configuration file read into its sections. Keys follow the names of the
 * layer builder methods (#14); a missing section is `null`.
 *
 * Both formats are read into one tree that keeps scalar text as written, so
 * `"01"` stays text. Unknown keys, duplicate keys, mutually exclusive keys
 * and YAML anchors, aliases and tags are rejected with the key path and, for
 * YAML, the line and column (#14). Nothing is read from files (#2).
 */
@ConsistentCopyVisibility
public data class Config internal constructor(
    public val schemas: List<SchemaEntry>,
    public val parser: ParserSection?,
    public val mapper: MapperSection?,
    public val resp: RespSection?,
    public val limits: LimitsSection?,
    internal val source: Source,
) {
    /**
     * Calls the layer builders, one builder method per key (#3), with the
     * caller-defined ops and formats of `registry`. An error of a layer
     * builder is reported as [LoadErrorKind.Spec] at the most specific key
     * path it can be traced to, with the position of its node (#314). After
     * the layer builders succeed, the first error of [check] fails the build
     * as [LoadErrorKind.Diagnostic].
     *
     * @throws LoadException
     */
    public fun build(registry: Registry): Specs =
        try {
            buildSpecs(this, registry)
        } catch (err: LoadException) {
            val position = if (err.position == null) positionAt(source.root, err.path) else null
            throw if (position == null) err else err.withPosition(position)
        }

    override fun toString(): String =
        "Config(schemas=$schemas, parser=$parser, mapper=$mapper, resp=$resp, limits=$limits)"

    /**
     * Checks the sections against each other, and the `timestamp` formats and
     * classification rules of the mapper section, on the model alone, without
     * a [Registry]. A check runs only when every section it reads is present (#14); a mapper
     * section referencing an undefined schema is left to [build].
     */
    public fun check(): Report = checkSections(this)

    /**
     * The lineage of the mapper's output schema, computed from the model
     * alone like [check], without a [Registry]: caller-defined ops and formats
     * appear by their configured names. The model is not validated; `null`
     * without a mapper section or when it names an undefined schema (#66).
     */
    public fun lineage(): Lineage? = lineageOf(this)

    public companion object {
        /** @throws LoadException */
        @JvmStatic
        public fun fromYaml(text: String): Config = decode(readYaml(text.removePrefix("\uFEFF")))

        /** @throws LoadException */
        @JvmStatic
        public fun fromJson(text: String): Config = decode(readJson(text.removePrefix("\uFEFF")))
    }
}

public class SchemaEntry internal constructor(
    public val name: String,
    public val version: Long,
    public val fields: List<FieldEntry>,
    internal val position: Position?,
) {
    override fun equals(other: Any?): Boolean =
        other is SchemaEntry && name == other.name && version == other.version && fields == other.fields

    override fun hashCode(): Int = listOf(name, version, fields).hashCode()

    override fun toString(): String = "SchemaEntry(name=$name, version=$version, fields=$fields)"
}

/** One output field, written with the key `type` for [type]. */
public class FieldEntry internal constructor(
    public val name: String,
    public val type: Type,
    public val isRequired: Boolean,
    public val isDeprecated: Boolean,
    /** A list of values of [type], holding at most [maxItems] (#150). */
    public val isList: Boolean,
    public val maxItems: Int?,
    internal val position: Position?,
) {
    private fun key(): List<Any?> = listOf(name, type, isRequired, isDeprecated, isList, maxItems)

    override fun equals(other: Any?): Boolean = other is FieldEntry && key() == other.key()

    override fun hashCode(): Int = key().hashCode()

    override fun toString(): String =
        "FieldEntry(name=$name, type=$type, isRequired=$isRequired, isDeprecated=$isDeprecated, " +
            "isList=$isList, maxItems=$maxItems)"
}

public class ParserSection internal constructor(
    public val format: FormatEntry,
    /** Field names and their paths in the raw record, in declared order. */
    public val fields: List<Pair<String, String>>,
    public val bodies: List<BodyEntry>,
    public val isEmptyAsNone: Boolean,
    /** Texts read as absent, such as `-` (#95). */
    public val noneValues: List<String>,
    /** Paths of fields that are known but not read (#252). */
    public val ignored: List<String>,
    /** The names of the columns of a `delimited` record (#125). */
    public val columns: List<String>,
    /** Whether a `delimited` input starts with a header. */
    public val hasHeader: Boolean,
    /** Where a `kv` value without quotes ends (#330). */
    public val valueEnd: ValueEnd,
    internal val fieldPositions: List<Position?>,
) {
    private fun key(): List<Any?> = listOf(format, fields, bodies, isEmptyAsNone, noneValues, ignored, columns, hasHeader, valueEnd)

    override fun equals(other: Any?): Boolean = other is ParserSection && key() == other.key()

    override fun hashCode(): Int = key().hashCode()

    override fun toString(): String =
        "ParserSection(format=$format, fields=$fields, bodies=$bodies, isEmptyAsNone=$isEmptyAsNone, " +
            "noneValues=$noneValues, ignored=$ignored, columns=$columns, hasHeader=$hasHeader, valueEnd=$valueEnd)"
}

/** The `format` key with its sibling argument keys. */
public sealed interface FormatEntry {
    public data object Json : FormatEntry

    /** `delimiter` is a code point. */
    @ConsistentCopyVisibility
    public data class Delimited internal constructor(
        public val delimiter: Int,
    ) : FormatEntry

    @ConsistentCopyVisibility
    public data class Regex internal constructor(
        public val pattern: String,
    ) : FormatEntry

    /** The delimiters are code points. */
    @ConsistentCopyVisibility
    public data class Kv internal constructor(
        public val pairDelimiter: Int,
        public val keyValueDelimiter: Int,
    ) : FormatEntry

    public data object Text : FormatEntry

    /**
     * A parser registered by the caller, with the remaining keys of the
     * section as its arguments.
     */
    @ConsistentCopyVisibility
    public data class Custom internal constructor(
        public val name: String,
        public val arguments: Arguments,
    ) : FormatEntry
}

/**
 * A body parsed from the text at [path], written as `path` next to the keys
 * of a parser section.
 */
@ConsistentCopyVisibility
public data class BodyEntry internal constructor(
    public val path: String,
    public val parser: ParserSection,
)

@ConsistentCopyVisibility
public data class MapperSection internal constructor(
    public val schema: SchemaRef,
    /** Read before the rules, which take their fields like those of the parser (#320). */
    public val classifiers: List<ClassifierEntry>,
    public val rules: List<RuleEntry>,
    public val isExplicitRules: Boolean,
)

/** A reference to an entry of `schemas`. The version is always given (#14). */
public class SchemaRef internal constructor(
    public val name: String,
    public val version: Long,
    internal val position: Position?,
) {
    override fun equals(other: Any?): Boolean = other is SchemaRef && name == other.name && version == other.version

    override fun hashCode(): Int = 31 * name.hashCode() + version.hashCode()

    override fun toString(): String = "SchemaRef(name=$name, version=$version)"
}

/** Rules that give several fields at once from one text (#320). */
public class ClassifierEntry internal constructor(
    /** `from`, `coalesce` or `template`. */
    public val source: SourceEntry,
    public val via: List<OpEntry>,
    public val fields: List<String>,
    public val rules: List<ClassifierRuleEntry>,
    /** The value of each field when no rule applies. */
    public val default: List<Pair<String, String>>,
    internal val sourcePositions: List<Position?>,
    internal val fieldPositions: List<Position?>,
) {
    private fun key(): List<Any?> = listOf(source, via, fields, rules, default)

    override fun equals(other: Any?): Boolean = other is ClassifierEntry && key() == other.key()

    override fun hashCode(): Int = key().hashCode()

    override fun toString(): String = "ClassifierEntry(source=$source, via=$via, fields=$fields, rules=$rules, default=$default)"
}

/** One rule of a classifier, with a `pattern`, a `when` or both, and the value of each field it gives (#320). */
@ConsistentCopyVisibility
public data class ClassifierRuleEntry internal constructor(
    public val pattern: String?,
    public val condition: ConditionEntry?,
    public val values: List<Pair<String, String>>,
)

public class RuleEntry internal constructor(
    public val target: String,
    public val source: SourceEntry,
    public val fallback: String?,
    public val via: List<OpEntry>,
    /** The value taken when no source text is read (#95). */
    public val default: String?,
    /** The condition under which the rule applies (#309). */
    public val condition: ConditionEntry?,
    internal val targetPosition: Position?,
    internal val sourcePositions: List<Position?>,
    internal val fallbackPosition: Position?,
) {
    private fun key(): List<Any?> = listOf(target, source, fallback, via, default, condition)

    override fun equals(other: Any?): Boolean = other is RuleEntry && key() == other.key()

    override fun hashCode(): Int = key().hashCode()

    override fun toString(): String =
        "RuleEntry(target=$target, source=$source, fallback=$fallback, via=$via, default=$default, condition=$condition)"
}

/** The `when` of a rule: a test on a parser field, or `all` or `any` with the conditions they hold (#309, #318). */
public sealed interface ConditionEntry {
    /** A parser field, the ops applied to its text and exactly one test on it. */
    public class Test internal constructor(
        public val field: String,
        public val via: List<OpEntry>,
        public val test: TestEntry,
        internal val fieldPosition: Position?,
    ) : ConditionEntry {
        private fun key(): List<kotlin.Any?> = listOf(field, via, test)

        override fun equals(other: kotlin.Any?): Boolean = other is Test && key() == other.key()

        override fun hashCode(): Int = key().hashCode()

        override fun toString(): String = "Test(field=$field, via=$via, test=$test)"
    }

    @ConsistentCopyVisibility
    public data class All internal constructor(
        public val conditions: List<ConditionEntry>,
    ) : ConditionEntry

    @ConsistentCopyVisibility
    public data class Any internal constructor(
        public val conditions: List<ConditionEntry>,
    ) : ConditionEntry
}

/** The test of a condition, written as the key `equals`, `in`, `matches`, `exists`, `gt`, `gte`, `lt` or `lte`. */
public sealed interface TestEntry {
    @ConsistentCopyVisibility
    public data class Equals internal constructor(
        public val text: String,
    ) : TestEntry

    @ConsistentCopyVisibility
    public data class In internal constructor(
        public val texts: List<String>,
    ) : TestEntry

    @ConsistentCopyVisibility
    public data class Matches internal constructor(
        public val pattern: String,
    ) : TestEntry

    @ConsistentCopyVisibility
    public data class Exists internal constructor(
        public val isExpected: Boolean,
    ) : TestEntry

    /** A comparison with a number, kept as written (#318). */
    @ConsistentCopyVisibility
    public data class Compare internal constructor(
        public val comparison: Comparison,
        public val number: String,
    ) : TestEntry
}

/** The source of a rule: exactly one of `from`, `coalesce`, `constant`, `template` and `candidates`. */
public sealed interface SourceEntry {
    @ConsistentCopyVisibility
    public data class From internal constructor(
        public val name: String,
    ) : SourceEntry

    @ConsistentCopyVisibility
    public data class Coalesce internal constructor(
        public val names: List<String>,
    ) : SourceEntry

    @ConsistentCopyVisibility
    public data class Constant internal constructor(
        public val value: String,
    ) : SourceEntry

    /** A text with `{name}` for the parser field `name` (#209). */
    @ConsistentCopyVisibility
    public data class Template internal constructor(
        public val template: String,
    ) : SourceEntry

    /** Sources with their own ops; the first that gives a value is taken (#331). */
    @ConsistentCopyVisibility
    public data class Candidates internal constructor(
        public val candidates: List<CandidateEntry>,
    ) : SourceEntry
}

/**
 * One item of `candidates`: `from` or `template`, and the ops applied to its
 * text before those of the rule (#331).
 */
public class CandidateEntry internal constructor(
    public val source: SourceEntry,
    public val via: List<OpEntry>,
    internal val sourcePositions: List<Position?>,
) {
    override fun equals(other: Any?): Boolean = other is CandidateEntry && source == other.source && via == other.via

    override fun hashCode(): Int = 31 * source.hashCode() + via.hashCode()

    override fun toString(): String = "CandidateEntry(source=$source, via=$via)"
}

/** One item of `via`: an op name, or a map from one op name to its arguments. */
public sealed interface OpEntry {
    public data object Trim : OpEntry

    /** Without [index], the parts are the items of a list field (#150). `separator` is a code point. */
    @ConsistentCopyVisibility
    public data class Split internal constructor(
        public val separator: Int,
        public val index: Int?,
    ) : OpEntry

    @ConsistentCopyVisibility
    public data class Extract internal constructor(
        public val pattern: String,
    ) : OpEntry

    /** Every match of [pattern] replaced with [with] (#209). */
    @ConsistentCopyVisibility
    public data class Replace internal constructor(
        public val pattern: String,
        public val with: String,
    ) : OpEntry

    /**
     * Entries in declared order. A text not in the table takes [default],
     * stays as it is with [isKeepUnmatched], or yields no value (#95).
     */
    @ConsistentCopyVisibility
    public data class Lookup internal constructor(
        public val table: List<Pair<String, String>>,
        public val default: String?,
        public val isKeepUnmatched: Boolean,
    ) : OpEntry

    /** [year] and [offset] or [timeZone] fill what a format does not read (#95, #208). */
    @ConsistentCopyVisibility
    public data class Timestamp internal constructor(
        public val formats: List<String>,
        public val year: Int?,
        public val offset: String?,
        public val timeZone: String?,
    ) : OpEntry

    /**
     * `(pattern, value)` rules in declared order; a text no pattern matches
     * takes [default], or yields no value (#151).
     */
    @ConsistentCopyVisibility
    public data class Classify internal constructor(
        public val rules: List<Pair<String, String>>,
        public val default: String?,
    ) : OpEntry

    public data object EmptyAsNone : OpEntry

    public data object Lowercase : OpEntry

    public data object Uppercase : OpEntry

    /** An op registered by the caller. */
    @ConsistentCopyVisibility
    public data class Custom internal constructor(
        public val name: String,
        public val arguments: Arguments,
    ) : OpEntry
}

@ConsistentCopyVisibility
public data class RespSection internal constructor(
    public val schema: SchemaRef,
    public val isStrict: Boolean,
)

/**
 * Limits of the regular expressions of the configuration: sizes in MiB (#193) or, for
 * [regexSizeKib], in KiB (#332), and the steps of the patterns that need backtracking
 * (#196). [regexSizeKib] is not given together with [regexSizeMib].
 */
@ConsistentCopyVisibility
public data class LimitsSection internal constructor(
    public val regexSizeMib: Long?,
    public val regexSizeKib: Long?,
    public val regexCacheMib: Long?,
    public val classifyCacheMib: Long?,
    public val backtrackSteps: Long?,
)

private val PARSER_KEYS = listOf("format", "fields", "bodies", "empty_as_none", "none_values")

internal val BUILT_IN_FORMATS: List<Pair<String, List<String>>> =
    listOf(
        "json" to listOf("ignored"),
        "delimited" to listOf("delimiter", "columns", "header"),
        "regex" to listOf("pattern"),
        "kv" to listOf("pair_delimiter", "key_value_delimiter", "value_end", "ignored"),
        "text" to listOf(),
    )

internal val BUILT_IN_OPS: List<Pair<String, List<String>>> =
    listOf(
        "trim" to listOf(),
        "split" to listOf("separator", "index"),
        "extract" to listOf("pattern"),
        "replace" to listOf("pattern", "with"),
        "lowercase" to listOf(),
        "uppercase" to listOf(),
        "lookup" to listOf("table", "default", "keep_unmatched"),
        "timestamp" to listOf("formats", "year", "offset", "time_zone"),
        "classify" to listOf("rules", "default"),
        "empty_as_none" to listOf(),
    )

internal fun builtInKeys(
    builtIn: List<Pair<String, List<String>>>,
    name: String,
): List<String>? = builtIn.find { it.first == name }?.second

private fun decode(root: Node): Config {
    rejectDuplicateKeys(root, "")
    val map = Cursor(root, "").map()
    map.allow(listOf("schemas", "parser", "mapper", "resp", "limits"))
    return Config(
        schemas = map.get("schemas")?.list(::schema).orEmpty().readOnly(),
        parser = map.get("parser")?.let { parser(it.map(), emptyList()) },
        mapper = map.get("mapper")?.let(::mapper),
        resp = map.get("resp")?.let(::resp),
        limits = map.get("limits")?.let(::limits),
        source = Source(root),
    )
}

private fun limits(cursor: Cursor): LimitsSection {
    val map = cursor.map()
    map.allow(listOf("regex_size_mib", "regex_size_kib", "regex_cache_mib", "classify_cache_mib", "backtrack_steps"))
    map.atMostOneOf(listOf("regex_size_mib", "regex_size_kib"))
    return LimitsSection(
        regexSizeMib = map.get("regex_size_mib")?.integer(U32_MAX),
        regexSizeKib = map.get("regex_size_kib")?.integer(U32_MAX, min = 1),
        regexCacheMib = map.get("regex_cache_mib")?.integer(U32_MAX),
        classifyCacheMib = map.get("classify_cache_mib")?.integer(U32_MAX),
        backtrackSteps = map.get("backtrack_steps")?.integer(U32_MAX),
    )
}

private fun schema(cursor: Cursor): SchemaEntry {
    val position = cursor.node.position
    val map = cursor.map()
    map.allow(listOf("name", "version", "fields"))
    return SchemaEntry(
        name = map.require("name").string(),
        version = map.require("version").integer(U32_MAX),
        fields = map.require("fields").list(::field).readOnly(),
        position = position,
    )
}

private fun field(cursor: Cursor): FieldEntry {
    val position = cursor.node.position
    val map = cursor.map()
    map.allow(listOf("name", "type", "required", "deprecated", "list", "max_items"))
    val type = map.require("type")
    return FieldEntry(
        name = map.require("name").string(),
        type = fieldType(type),
        isRequired = map.flag("required"),
        isDeprecated = map.flag("deprecated"),
        isList = map.flag("list"),
        maxItems = map.get("max_items")?.integer(Int.MAX_VALUE.toLong())?.toInt(),
        position = position,
    )
}

private fun fieldType(cursor: Cursor): Type =
    when (val name = cursor.string()) {
        "string" -> Type.STRING
        "int" -> Type.INT
        "float" -> Type.FLOAT
        "bool" -> Type.BOOL
        "timestamp" -> Type.TIMESTAMP
        "ip" -> Type.IP
        else -> throw cursor.error(LoadErrorKind.UnknownFieldType(name))
    }

private fun parser(
    map: MapReader,
    extraKeys: List<String>,
): ParserSection {
    val format = map.require("format")
    val name = format.string()
    val formatKeys =
        builtInKeys(BUILT_IN_FORMATS, name)
            ?: return parserSection(
                map,
                FormatEntry.Custom(name, arguments(map, PARSER_KEYS + extraKeys, format.node.position)),
            )
    map.allow(PARSER_KEYS + extraKeys + formatKeys)
    val entry =
        when (name) {
            "delimited" -> FormatEntry.Delimited(map.require("delimiter").character())
            "regex" -> FormatEntry.Regex(map.require("pattern").string())
            "kv" ->
                FormatEntry.Kv(
                    map.require("pair_delimiter").character(),
                    map.require("key_value_delimiter").character(),
                )
            "text" -> FormatEntry.Text
            else -> FormatEntry.Json
        }
    return parserSection(map, entry)
}

private fun arguments(
    map: MapReader,
    excluded: List<String>,
    position: Position?,
): Arguments = Arguments(map.entries.filter { it.key.text !in excluded }, map.cursor.path, position)

private fun parserSection(
    map: MapReader,
    format: FormatEntry,
): ParserSection {
    val fields = map.get("fields")?.let(::locatedStringMap) ?: emptyList()
    return ParserSection(
        format = format,
        fields = fields.map { it.first }.readOnly(),
        fieldPositions = fields.map { it.second },
        bodies = map.get("bodies")?.list(::body).orEmpty().readOnly(),
        isEmptyAsNone = map.flag("empty_as_none"),
        noneValues = map.get("none_values")?.list(Cursor::string).orEmpty().readOnly(),
        ignored =
            when (format) {
                FormatEntry.Json, is FormatEntry.Kv -> map.get("ignored")?.list(Cursor::string).orEmpty().readOnly()
                else -> emptyList()
            },
        columns = if (format is FormatEntry.Delimited) map.get("columns")?.list(Cursor::string).orEmpty().readOnly() else emptyList(),
        hasHeader = format is FormatEntry.Delimited && map.flag("header"),
        valueEnd = (if (format is FormatEntry.Kv) map.get("value_end")?.let(::valueEnd) else null) ?: ValueEnd.PAIR_DELIMITER,
    )
}

private fun valueEnd(cursor: Cursor): ValueEnd =
    when (val name = cursor.string()) {
        "pair_delimiter" -> ValueEnd.PAIR_DELIMITER
        "next_key" -> ValueEnd.NEXT_KEY
        else -> throw cursor.error(LoadErrorKind.UnknownValueEnd(name))
    }

private fun body(cursor: Cursor): BodyEntry {
    val map = cursor.map()
    return BodyEntry(
        path = map.require("path").string(),
        parser = parser(map, listOf("path")),
    )
}

private fun mapper(cursor: Cursor): MapperSection {
    val map = cursor.map()
    map.allow(listOf("schema", "classifiers", "rules", "explicit_rules"))
    return MapperSection(
        schema = schemaRef(map.require("schema")),
        classifiers = map.get("classifiers")?.list(::classifier).orEmpty().readOnly(),
        rules = map.get("rules")?.list(::rule).orEmpty().readOnly(),
        isExplicitRules = map.flag("explicit_rules"),
    )
}

private fun resp(cursor: Cursor): RespSection {
    val map = cursor.map()
    map.allow(listOf("schema", "strict"))
    return RespSection(
        schema = schemaRef(map.require("schema")),
        isStrict = map.flag("strict"),
    )
}

private fun schemaRef(cursor: Cursor): SchemaRef {
    val position = cursor.node.position
    val map = cursor.map()
    map.allow(listOf("name", "version"))
    return SchemaRef(
        name = map.require("name").string(),
        version = map.require("version").integer(U32_MAX),
        position = position,
    )
}

private fun source(
    map: MapReader,
    keys: List<String>,
): Pair<SourceEntry, List<Position?>> {
    val (key, cursor) = map.oneOf(keys)
    return when (key) {
        "from" -> SourceEntry.From(cursor.string()) to listOf(cursor.node.position)
        "coalesce" -> {
            val names = cursor.list(::locatedString)
            SourceEntry.Coalesce(names.map { it.first }.readOnly()) to names.map { it.second }
        }
        "template" -> SourceEntry.Template(cursor.string()) to listOf(cursor.node.position)
        "candidates" -> SourceEntry.Candidates(cursor.list(::candidate).readOnly()) to emptyList()
        else -> SourceEntry.Constant(cursor.string()) to emptyList()
    }
}

private fun candidate(cursor: Cursor): CandidateEntry {
    val map = cursor.map()
    map.allow(listOf("from", "template", "via"))
    val (source, sourcePositions) = source(map, listOf("from", "template"))
    return CandidateEntry(source, map.get("via")?.list(::op).orEmpty().readOnly(), sourcePositions)
}

private fun classifier(cursor: Cursor): ClassifierEntry {
    val map = cursor.map()
    map.allow(listOf("from", "coalesce", "template", "via", "fields", "rules", "default"))
    val (source, sourcePositions) = source(map, listOf("from", "coalesce", "template"))
    val fields = map.require("fields").list(::locatedString)
    val names = fields.map { it.first }

    fun values(cursor: Cursor): List<Pair<String, String>> {
        cursor.map().allow(names)
        return stringMap(cursor).readOnly()
    }
    return ClassifierEntry(
        source = source,
        sourcePositions = sourcePositions,
        via = map.get("via")?.list(::op).orEmpty().readOnly(),
        fields = names.readOnly(),
        fieldPositions = fields.map { it.second },
        rules =
            map.require("rules").list { item ->
                val rule = item.map()
                rule.allow(listOf("pattern", "when", "values"))
                val pattern = rule.get("pattern")
                val condition = rule.get("when")
                if (pattern == null && condition == null) rule.oneOf(listOf("pattern", "when"))
                ClassifierRuleEntry(pattern?.string(), condition?.let(::condition), values(rule.require("values")))
            }.readOnly(),
        default = map.get("default")?.let(::values).orEmpty().readOnly(),
    )
}

private fun rule(cursor: Cursor): RuleEntry {
    val map = cursor.map()
    map.allow(listOf("target", "from", "coalesce", "constant", "template", "candidates", "fallback", "via", "default", "when"))
    val (source, sourcePositions) = source(map, listOf("from", "coalesce", "constant", "template", "candidates"))
    map.atMostOneOf(listOf("candidates", "fallback"))
    val fallbackCursor = map.get("fallback")
    val fallback = fallbackCursor?.string()
    val target = map.require("target")
    return RuleEntry(
        target = target.string(),
        targetPosition = target.node.position,
        source = source,
        fallback = fallback,
        sourcePositions = sourcePositions,
        fallbackPosition = fallbackCursor?.node?.position,
        via = map.get("via")?.list(::op).orEmpty().readOnly(),
        default = map.get("default")?.string(),
        condition = map.get("when")?.let(::condition),
    )
}

private val TEST_KEYS = listOf("equals", "in", "matches", "exists") + Comparison.entries.sortedBy { it.key }.map { it.key }

private fun condition(cursor: Cursor): ConditionEntry {
    val map = cursor.map()
    map.allow(listOf("field", "via", "all", "any") + TEST_KEYS)
    val (key, first) = map.oneOf(listOf("field", "all", "any"))
    if (key != "field") {
        map.atMostOneOf(listOf(key, "via") + TEST_KEYS)
        val conditions = first.list(::condition).readOnly()
        return if (key == "all") ConditionEntry.All(conditions) else ConditionEntry.Any(conditions)
    }
    val (testKey, testCursor) = map.oneOf(TEST_KEYS)
    val test =
        when (testKey) {
            "equals" -> TestEntry.Equals(testCursor.string())
            "in" -> TestEntry.In(testCursor.list { it.string() }.readOnly())
            "matches" -> TestEntry.Matches(testCursor.string())
            "exists" -> {
                map.atMostOneOf(listOf("via", "exists"))
                TestEntry.Exists(testCursor.bool())
            }
            else -> TestEntry.Compare(Comparison.entries.first { it.key == testKey }, testCursor.number())
        }
    return ConditionEntry.Test(first.string(), map.get("via")?.list(::op).orEmpty().readOnly(), test, first.node.position)
}

private fun op(cursor: Cursor): OpEntry =
    when (val value = cursor.node.value) {
        is NodeValue.Plain -> opByName(value.text, cursor)
        is NodeValue.Text -> opByName(value.text, cursor)
        is NodeValue.Map -> {
            val map = cursor.map()
            val entries = map.entries()
            if (entries.size != 1) throw map.conflict()
            val (name, arguments) = entries[0]
            opWithArguments(name, arguments)
        }
        else -> throw cursor.error(LoadErrorKind.TypeMismatch(ValueKind.OP))
    }

private fun opByName(
    name: String,
    cursor: Cursor,
): OpEntry {
    val empty = Node(NodeValue.Map(emptyList()), cursor.node.position)
    return opWithArguments(name, Cursor(empty, keyPath(cursor.path, name)))
}

private fun opWithArguments(
    name: String,
    cursor: Cursor,
): OpEntry {
    val position = cursor.node.position
    val map = cursor.map()
    val keys = builtInKeys(BUILT_IN_OPS, name) ?: return OpEntry.Custom(name, arguments(map, emptyList(), position))
    map.allow(keys)
    return when (name) {
        "split" ->
            OpEntry.Split(
                separator = map.require("separator").character(),
                index = map.get("index")?.integer(Int.MAX_VALUE.toLong())?.toInt(),
            )
        "extract" -> OpEntry.Extract(map.require("pattern").string())
        "replace" -> OpEntry.Replace(map.require("pattern").string(), map.require("with").string())
        "lookup" -> {
            val unmatched = map.atMostOneOf(listOf("default", "keep_unmatched"))
            OpEntry.Lookup(
                table = stringMap(map.require("table")).readOnly(),
                default = if (unmatched?.first == "default") unmatched.second.string() else null,
                isKeepUnmatched = if (unmatched?.first == "keep_unmatched") unmatched.second.bool() else false,
            )
        }
        "timestamp" ->
            OpEntry.Timestamp(
                formats = map.require("formats").list(Cursor::string).readOnly(),
                year = map.get("year")?.integer(Int.MAX_VALUE.toLong())?.toInt(),
                offset = map.get("offset")?.string(),
                timeZone = map.get("time_zone")?.string(),
            )
        "classify" ->
            OpEntry.Classify(
                rules =
                    map.require("rules").list { item ->
                        val rule = item.map()
                        rule.allow(listOf("pattern", "value"))
                        rule.require("pattern").string() to rule.require("value").string()
                    }.readOnly(),
                default = map.get("default")?.string(),
            )
        "trim" -> OpEntry.Trim
        "lowercase" -> OpEntry.Lowercase
        "uppercase" -> OpEntry.Uppercase
        else -> OpEntry.EmptyAsNone
    }
}

private fun stringMap(cursor: Cursor): List<Pair<String, String>> = cursor.map().entries().map { (key, value) -> key to value.string() }

private fun locatedStringMap(cursor: Cursor): List<Pair<Pair<String, String>, Position?>> =
    cursor.map().entries().map { (key, value) -> (key to value.string()) to value.node.position }

private fun locatedString(cursor: Cursor): Pair<String, Position?> = cursor.string() to cursor.node.position

internal fun <T> List<T>.readOnly(): List<T> = Collections.unmodifiableList(toList())
