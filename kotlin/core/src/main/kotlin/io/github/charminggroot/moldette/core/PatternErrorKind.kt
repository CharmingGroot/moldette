package io.github.charminggroot.moldette.core

/** Why a regular expression was rejected (#194). */
public enum class PatternErrorKind(
    private val text: String,
) {
    /** The pattern is not valid in the syntax of the Rust `regex` crate. */
    SYNTAX("syntax error"),

    /** Look-ahead or look-behind, such as `(?=...)`. */
    LOOK_AROUND("look-around is not supported"),

    /** A backreference, such as `\1` or `\k<name>`. */
    BACKREFERENCE("backreferences are not supported"),

    /** An atomic group, `(?>...)`. */
    ATOMIC_GROUP("atomic groups are not supported"),

    /** A repetition applied to a repetition without a group, such as the possessive `a++`. */
    NESTED_REPETITION("a repetition of a repetition needs a group"),

    /** The pattern exceeds a limit of the implementation, such as what RE2/J can express. */
    LIMIT("exceeds a limit"),

    /** The pattern of an `extract` op does not have exactly one capture group (#335). */
    CAPTURE_GROUPS("needs exactly one capture group; `(?:...)` groups without capturing"),
    ;

    override fun toString(): String = text
}
