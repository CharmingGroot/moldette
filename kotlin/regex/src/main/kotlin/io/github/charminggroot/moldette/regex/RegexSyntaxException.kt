package io.github.charminggroot.moldette.regex

/**
 * A pattern that the Rust `regex` crate rejects, or one whose meaning the
 * regular expression engine of the JVM implementation cannot express.
 */
public class RegexSyntaxException internal constructor(
    public val pattern: String,
    message: String,
) : IllegalArgumentException("$message in pattern `$pattern`")
