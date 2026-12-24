package io.github.charminggroot.moldette.config

/**
 * The diagnostics of [Config.check], in the order of the sections `schemas`,
 * `parser`, `mapper` and `resp`.
 */
public class Report internal constructor(
    diagnostics: List<Diagnostic>,
) {
    public val diagnostics: List<Diagnostic> = diagnostics.readOnly()

    public fun hasErrors(): Boolean = firstError() != null

    internal fun firstError(): Diagnostic? = diagnostics.find { it.severity == Severity.ERROR }

    override fun equals(other: Any?): Boolean = other is Report && diagnostics == other.diagnostics

    override fun hashCode(): Int = diagnostics.hashCode()

    override fun toString(): String = "Report(diagnostics=$diagnostics)"
}

/**
 * A problem between sections or in the mapper section, with the key path
 * and, for YAML, the position of the node it concerns.
 */
@ConsistentCopyVisibility
public data class Diagnostic internal constructor(
    public val kind: DiagnosticKind,
    /** The key path of the node, such as `mapper.rules[0].coalesce[1]`. */
    public val path: String,
    public val position: Position?,
) {
    public val severity: Severity
        get() =
            when (kind) {
                is DiagnosticKind.UnknownSourceField,
                is DiagnosticKind.AbsentRequiredField,
                is DiagnosticKind.SchemaMismatch,
                is DiagnosticKind.ListSourceOfScalarField,
                is DiagnosticKind.SplitOfListSource,
                is DiagnosticKind.ListSourceInTemplate,
                is DiagnosticKind.ListSourceInCondition,
                is DiagnosticKind.ListSourceInClassifier,
                is DiagnosticKind.ClassifiedParserField,
                -> Severity.ERROR
                is DiagnosticKind.AbsentField,
                is DiagnosticKind.UnreadField,
                is DiagnosticKind.DeprecatedField,
                is DiagnosticKind.YearWithoutCentury,
                is DiagnosticKind.UtcNameWithoutOffset,
                is DiagnosticKind.RepeatedRule,
                is DiagnosticKind.RuleForEveryText,
                -> Severity.WARNING
            }

    /** The key path, the problem and the position, such as `resp.schema: ... at line 9, column 11`. */
    public val message: String get() = located(path, kind.message, position)
}

/** Whether a diagnostic fails [Config.build]. */
public enum class Severity {
    ERROR,
    WARNING,
}

/** What is wrong between sections or in the mapper section. */
public sealed interface DiagnosticKind {
    public val message: String

    /**
     * A rule, one of its `candidates`, a classifier or a `when` names a field
     * that neither the parser outputs nor, for a rule of the mapper, a
     * classifier gives. An error.
     */
    public data class UnknownSourceField(
        public val name: String,
    ) : DiagnosticKind {
        override val message: String get() = "the parser outputs no field `$name`"
    }

    /**
     * A required schema field has no rule and no parser field of the same
     * name to read, so every record misses it. An error.
     */
    public data class AbsentRequiredField(
        public val name: String,
    ) : DiagnosticKind {
        override val message: String get() = "required field `$name` has no source in any record"
    }

    /**
     * An optional schema field has no rule and no parser field of the same
     * name to read. A warning. Deprecated fields are reported as neither
     * absent nor required.
     */
    public data class AbsentField(
        public val name: String,
    ) : DiagnosticKind {
        override val message: String get() = "field `$name` has no source in any record"
    }

    /** No rule reads the field of the parser or a classifier. A warning. */
    public data class UnreadField(
        public val name: String,
    ) : DiagnosticKind {
        override val message: String get() = "no rule reads field `$name`"
    }

    /**
     * A deprecated schema field is the target of a rule, or is mapped from
     * the parser field of the same name. A warning.
     */
    public data class DeprecatedField(
        public val name: String,
    ) : DiagnosticKind {
        override val message: String get() = "deprecated field `$name` is mapped"
    }

    /**
     * The resp section references another schema than the one the mapper
     * section maps to, given here. An error.
     */
    public data class SchemaMismatch(
        public val name: String,
        public val version: Long,
    ) : DiagnosticKind {
        override val message: String get() = "the mapper maps to schema `$name` version $version"
    }

    /**
     * A field that is not a list reads a parser field whose JSON path reads
     * every element of an array (#150). An error.
     */
    public data class ListSourceOfScalarField(
        public val field: String,
        public val source: String,
    ) : DiagnosticKind {
        override val message: String get() = "field `${this.field}` is not a list but reads the list of parser field `$source`"
    }

    /**
     * A rule splits into items with a `split` without `index` while it reads
     * a parser field that already gives the items (#150). An error.
     */
    public data class SplitOfListSource(
        public val field: String,
        public val source: String,
    ) : DiagnosticKind {
        override val message: String get() = "field `${this.field}` splits parser field `$source`, which already gives the items"
    }

    /**
     * The `template` of a rule names a parser field whose JSON path reads
     * every element of an array (#209). An error.
     */
    public data class ListSourceInTemplate(
        public val field: String,
        public val source: String,
    ) : DiagnosticKind {
        override val message: String get() = "the template of field `${this.field}` names parser field `$source`, which gives a list"
    }

    /**
     * The `when` of a rule tests the text of a parser field whose JSON path
     * reads every element of an array, which has no text (#309). An error.
     */
    public data class ListSourceInCondition(
        public val field: String,
        public val source: String,
    ) : DiagnosticKind {
        override val message: String
            get() = "the condition of field `${this.field}` tests the text of parser field `$source`, which gives a list"
    }

    /**
     * A classifier reads the text of a parser field whose JSON path reads
     * every element of an array, or a condition in it tests the text (#320).
     * An error.
     */
    public data class ListSourceInClassifier(
        public val source: String,
    ) : DiagnosticKind {
        override val message: String get() = "a classifier reads the text of parser field `$source`, which gives a list"
    }

    /** A classifier gives a field that the parser outputs as well (#320). An error. */
    public data class ClassifiedParserField(
        public val name: String,
    ) : DiagnosticKind {
        override val message: String get() = "the parser outputs a field `$name` as well"
    }

    /**
     * A branch of the `timestamp` format reads the last two digits of a year
     * without the century or the full year of the same calendar. A text that
     * takes the branch gets no year from the digits (#289). A warning,
     * reported with the key path of the format and without a position.
     */
    public data class YearWithoutCentury(
        public val format: String,
    ) : DiagnosticKind {
        override val message: String get() = "format `$format` can read the last two digits of a year without its century, which are not used as a year"
    }

    /**
     * A branch of the `timestamp` format has the word `Z`, `UTC` or `GMT` and
     * reads no offset, and the op has a `time_zone` or an `offset` other than
     * UTC. A text that takes the branch is read in that local time (#333). A
     * warning, reported with the key path of the format and without a
     * position.
     */
    public data class UtcNameWithoutOffset(
        public val format: String,
    ) : DiagnosticKind {
        override val message: String get() = "format `$format` has `Z`, `UTC` or `GMT` as text, which is read in the `time_zone` or `offset` of the op"
    }

    /**
     * A rule of a `classify` op or a classifier has the same `pattern` as the
     * rule at the key path `earlier`, which has no `when` or the same one, so
     * it never applies (#324). A warning.
     */
    public data class RepeatedRule(
        public val earlier: String,
    ) : DiagnosticKind {
        override val message: String get() = "`$earlier` always applies before this rule"
    }

    /**
     * The pattern of a rule of a `classify` op or a classifier matches every
     * text and the rule has no `when`, so no later rule with a pattern
     * applies (#324). A warning.
     */
    public data class RuleForEveryText(
        public val pattern: String,
    ) : DiagnosticKind {
        override val message: String get() = "later rules with a pattern never apply, as every text matches `$pattern`"
    }
}
