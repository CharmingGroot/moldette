package io.github.charminggroot.moldette.config

import io.github.charminggroot.moldette.core.SpecException

/**
 * An error found while reading a configuration, with the key path and, when
 * the reader reports one, the position of the offending node.
 */
public class LoadException internal constructor(
    public val kind: LoadErrorKind,
    /**
     * The key path of the node, such as `mapper.rules[2].via[0].split.index`.
     * Empty for the document itself.
     */
    public val path: String,
    /** The position of the node. JSON reports positions for syntax errors only. */
    public val position: Position?,
    /** What a valid value looks like, shown at the end of the message (#260). */
    private val hint: String? = null,
) : IllegalArgumentException(located(path, kind.message, position) + if (hint == null) "" else "; $hint") {
    internal fun withPosition(position: Position): LoadException = LoadException(kind, path, position, hint)

    internal companion object {
        fun fromDiagnostic(diagnostic: Diagnostic): LoadException =
            LoadException(LoadErrorKind.Diagnostic(diagnostic.kind), diagnostic.path, diagnostic.position)
    }
}

/** What is wrong with the configuration. */
public sealed interface LoadErrorKind {
    public val message: String

    /** The text is not valid YAML or JSON; holds the message of the reader. */
    public data class Syntax(
        public val detail: String,
    ) : LoadErrorKind {
        override val message: String get() = "syntax error: $detail"
    }

    public data object MultipleDocuments : LoadErrorKind {
        override val message: String get() = "more than one YAML document"
    }

    public data object AnchorOrAlias : LoadErrorKind {
        override val message: String get() = "YAML anchors and aliases are not allowed"
    }

    public data object Tag : LoadErrorKind {
        override val message: String get() = "YAML tags are not allowed"
    }

    public data object NestingTooDeep : LoadErrorKind {
        override val message: String get() = "nesting is too deep"
    }

    public data object NonScalarKey : LoadErrorKind {
        override val message: String get() = "a key must be a scalar"
    }

    public data class DuplicateKey(
        public val key: String,
    ) : LoadErrorKind {
        override val message: String get() = "key `$key` appears more than once"
    }

    public data class UnknownKey(
        public val key: String,
    ) : LoadErrorKind {
        override val message: String get() = "unknown key `$key`"
    }

    public data class MissingKey(
        public val key: String,
    ) : LoadErrorKind {
        override val message: String get() = "missing key `$key`"
    }

    /** None of the mutually exclusive keys is present. */
    public class MissingOneOf(
        keys: List<String>,
    ) : LoadErrorKind {
        public val keys: List<String> = keys.readOnly()
        override val message: String get() = "missing one of `${keys.joinToString("`, `")}`"

        override fun equals(other: Any?): Boolean = other is MissingOneOf && keys == other.keys

        override fun hashCode(): Int = keys.hashCode()

        override fun toString(): String = "MissingOneOf(keys=$keys)"
    }

    /** Two mutually exclusive keys are present. */
    public data class ConflictingKeys(
        public val first: String,
        public val second: String,
    ) : LoadErrorKind {
        override val message: String get() = "keys `$first` and `$second` cannot be used together"
    }

    /** The node has another kind than the one expected. */
    public data class TypeMismatch(
        public val expected: ValueKind,
    ) : LoadErrorKind {
        override val message: String get() = "expected ${expected.description}"
    }

    public data class IntegerOutOfRange(
        public val text: String,
    ) : LoadErrorKind {
        override val message: String get() = "integer `$text` is out of range"
    }

    public data class UnknownFieldType(
        public val name: String,
    ) : LoadErrorKind {
        override val message: String get() =
            "unknown field type `$name`; the types are string, int, float, bool, timestamp and ip"
    }

    /** The `value_end` of a `kv` parser is not one of its names. */
    public data class UnknownValueEnd(
        public val name: String,
    ) : LoadErrorKind {
        override val message: String get() = "unknown value end `$name`; the values are pair_delimiter and next_key"
    }

    /** No entry of `schemas` has this name and version. */
    public data class UnknownSchema(
        public val name: String,
        public val version: Long,
    ) : LoadErrorKind {
        override val message: String get() = "schema `$name` version $version is not defined"
    }

    /** Another entry of `schemas` has the same name and version. */
    public data class DuplicateSchema(
        public val name: String,
        public val version: Long,
    ) : LoadErrorKind {
        override val message: String get() = "schema `$name` version $version is defined more than once"
    }

    /** The op is neither built in nor in the [Registry]. */
    public data class UnknownOp(
        public val name: String,
    ) : LoadErrorKind {
        override val message: String get() = "unknown op `$name`"
    }

    /** The parser format is neither built in nor in the [Registry]. */
    public data class UnknownFormat(
        public val name: String,
    ) : LoadErrorKind {
        override val message: String get() = "unknown format `$name`"
    }

    /**
     * The op or parser built by the constructor registered under one name
     * reports another name, which `explain` and [Lineage] would show apart.
     */
    public data class NameMismatch(
        public val registered: String,
        public val reported: String,
    ) : LoadErrorKind {
        override val message: String get() = "registered as `$registered` but named `$reported`"
    }

    /** A layer builder or a registered constructor rejected the spec. */
    public class Spec(
        public val error: SpecException,
    ) : LoadErrorKind {
        override val message: String get() = error.message.orEmpty()

        override fun equals(other: Any?): Boolean =
            other is Spec && error.javaClass == other.error.javaClass && error.message == other.error.message

        override fun hashCode(): Int = message.hashCode()

        override fun toString(): String = "Spec(${error.javaClass.simpleName}: $message)"
    }

    /** The first error of the [Report] of [Config.check]. */
    public data class Diagnostic(
        public val kind: DiagnosticKind,
    ) : LoadErrorKind {
        override val message: String get() = kind.message
    }
}

/** The kind of node a key expects. */
public enum class ValueKind(
    internal val description: String,
) {
    MAP("a map"),
    SEQUENCE("a sequence"),
    STRING("a string"),
    BOOL("a bool"),
    INTEGER("a non-negative integer"),

    /** A finite number (#318). */
    NUMBER("a number"),
    CHARACTER("a single character"),

    /** An op name, or a map from one op name to its arguments. */
    OP("an op name or a map with one op name"),
}
