package io.github.charminggroot.moldette.regex

import io.github.charminggroot.moldette.core.PatternErrorKind

/**
 * A pattern that the Rust `regex` crate rejects, or one whose meaning the
 * regular expression engine of the JVM implementation cannot express.
 */
public class RegexSyntaxException internal constructor(
    public val pattern: String,
    message: String,
    public val kind: PatternErrorKind = PatternErrorKind.SYNTAX,
) : IllegalArgumentException("$message in pattern `$pattern`")
