package io.github.charminggroot.moldette.regex

import io.github.charminggroot.moldette.core.PatternErrorKind

import com.google.re2j.Pattern
import com.google.re2j.PatternSyntaxException
import java.util.Collections

/**
 * A pattern in the syntax of the Rust `regex` crate, compiled to an RE2/J
 * [Pattern] that matches what the Rust crate matches (#158).
 *
 * `\d`, `\s`, `\w`, Unicode classes and case-insensitive matching use the
 * Unicode tables of the Rust crate. A Unicode word boundary (`\b`, `\B`),
 * the special word boundaries, multi-line anchors with the `R` flag and
 * repetition counts above 1000 have no RE2/J equivalent and fail to compile.
 */
public class RustRegex private constructor(
    /** The pattern as written. */
    public val pattern: String,
    /** The RE2/J pattern with the same meaning. */
    public val compiled: Pattern,
    /** The name of each capture group by index; index 0, the whole match, has none. */
    public val captureNames: List<String?>,
    /**
     * Whether the pattern has a match of the empty text in some text, as
     * `can_match_empty` of `moldette-core` decides it (#209).
     */
    public val canMatchEmpty: Boolean,
    /**
     * A matcher that finds the same match in one scan, when the pattern is
     * anchored at both ends and one-pass (#181); `null` otherwise.
     */
    public val onePass: OnePassMatcher?,
) {
    /** The number of capture groups, including the whole match at index 0. */
    public val captureCount: Int get() = captureNames.size

    override fun toString(): String = pattern

    public companion object {
        /**
         * Whether the syntax of [pattern] shows that it matches in every text:
         * it matches the empty text at the start of every text or at the end
         * of every text, as `.*`, `^` and `disk|` do (#324). `false` for a
         * pattern whose syntax [compile] rejects.
         */
        @JvmStatic
        public fun matchesEveryText(pattern: String): Boolean =
            try {
                Parser(pattern).parse().matchesEveryText()
            } catch (_: RegexSyntaxException) {
                false
            }

        /** @throws RegexSyntaxException when the Rust crate rejects `pattern` or RE2/J cannot express it. */
        @JvmStatic
        public fun compile(pattern: String): RustRegex {
            val ast = Parser(pattern).parse()
            val translation = Translator(pattern).translate(ast)
            val compiled =
                try {
                    Pattern.compile(translation.re2j)
                } catch (e: PatternSyntaxException) {
                    throw RegexSyntaxException(
                        pattern,
                        "RE2/J cannot compile the pattern: ${e.description}",
                        PatternErrorKind.LIMIT,
                    )
                }
            check(compiled.groupCount() + 1 == translation.captureNames.size) { "capture groups of `$pattern`" }
            return RustRegex(
                pattern,
                compiled,
                Collections.unmodifiableList(translation.captureNames.toList()),
                ast.canMatchEmpty(),
                OnePassMatcher.of(pattern, ast, translation.captureNames.size),
            )
        }
    }
}
