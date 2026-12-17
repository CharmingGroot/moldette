package io.github.charminggroot.moldette.regex

import io.github.charminggroot.moldette.core.PatternErrorKind
import java.util.Collections

/**
 * What the patterns of one parser or mapper that need backtracking may use:
 * the steps on one text, or 0 to reject such patterns, and the bytes of a
 * compiled pattern, as `backtrack_steps` and `size` of `RegexLimits` in
 * `moldette-core` (#196).
 */
public data class BacktrackLimits(
    val steps: Long = 0,
    val size: Long = 10L shl 20,
) {
    init {
        require(steps >= 0 && size >= 0) { "a limit is negative" }
    }

    /**
     * Compiles `pattern` when it needs backtracking and [steps] allow it.
     * `null` is a pattern for [RustRegex].
     *
     * @throws RegexSyntaxException when the pattern is rejected.
     */
    public fun compile(pattern: String): BacktrackRegex? =
        if (steps == 0L) null else BacktrackRegex.compileIfNeeded(pattern, size)
}

/**
 * A pattern with look-around, backreferences, atomic groups or possessive
 * repetitions, which is matched by trying one way after another, like
 * `BacktrackRegex` of `moldette-core` (#196).
 *
 * Every instruction and every character that a search looks at is one step,
 * counted as the Rust implementation counts them, and a search that runs out
 * of steps stops. Its time is therefore bounded whatever the pattern and the
 * text are.
 */
public class BacktrackRegex private constructor(
    /** The pattern as written. */
    public val pattern: String,
    private val program: Program,
    /** The name of each capture group by index; index 0, the whole match, has none. */
    public val captureNames: List<String?>,
    /** Whether the pattern has a match of the empty text in some text. */
    public val canMatchEmpty: Boolean,
) {
    /** A matcher for `text` whose searches take at most `steps` steps together. */
    public fun matcher(
        text: String,
        steps: Long,
    ): BacktrackMatcher = BacktrackMatcher(program, text, steps)

    override fun toString(): String = pattern

    public companion object {
        private val BACKTRACKING =
            setOf(
                PatternErrorKind.LOOK_AROUND,
                PatternErrorKind.BACKREFERENCE,
                PatternErrorKind.ATOMIC_GROUP,
                PatternErrorKind.NESTED_REPETITION,
            )

        /**
         * Compiles `pattern` into at most `size` bytes when it needs
         * backtracking. `null` is a pattern for [RustRegex].
         *
         * @throws RegexSyntaxException when the pattern is rejected.
         */
        internal fun compileIfNeeded(
            pattern: String,
            size: Long,
        ): BacktrackRegex? {
            try {
                Parser(pattern).parse()
                return null
            } catch (e: RegexSyntaxException) {
                if (e.kind !in BACKTRACKING) throw e
            }
            val parser = BacktrackParser(pattern)
            val node = parser.parse()
            val names = Collections.unmodifiableList(parser.groupNames.toList())
            return BacktrackRegex(pattern, Compiler(pattern, size, names.size).compile(node), names, matchesEmpty(node))
        }
    }
}
