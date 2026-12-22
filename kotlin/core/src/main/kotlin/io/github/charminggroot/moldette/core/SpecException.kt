package io.github.charminggroot.moldette.core

/** An error found while building a spec. Data errors are never reported here. */
public sealed class SpecException(message: String) : IllegalArgumentException(message) {
    public class EmptyFieldName : SpecException("field name is empty")

    public class InvalidFieldName(public val name: String) :
        SpecException("field name `$name` contains `[` or `]`")

    public class DuplicateField(public val name: String) :
        SpecException("field `$name` is declared more than once")

    public class UnknownField(public val name: String) :
        SpecException("field `$name` is not in the output schema")

    public class DuplicateRule(public val name: String) :
        SpecException("field `$name` has a rule after a rule without `when`")

    public class InvalidPath(public val path: String) : SpecException("path `$path` is not valid")

    public class InvalidArgument(public val name: String, public val value: String) :
        SpecException("argument `$name` has invalid value `$value`")

    /** A regular expression was rejected; `name` is the argument it was given as (#194). */
    public class InvalidPattern(
        public val name: String,
        public val pattern: String,
        public val kind: PatternErrorKind,
    ) : SpecException("argument `$name` has pattern `$pattern`: $kind")
}
