package io.github.charminggroot.moldette.mapper

import io.github.charminggroot.moldette.core.FieldRecord
import io.github.charminggroot.moldette.regex.BacktrackLimits
import io.github.charminggroot.moldette.regex.BacktrackMatcher
import io.github.charminggroot.moldette.regex.BacktrackRegex
import io.github.charminggroot.moldette.regex.RustRegex

/**
 * A test on one source field that decides whether a rule applies, added to
 * the rule with [Rule.when] (#309).
 *
 * A test on the text of the field does not hold for a record without the
 * field, nor for a field that holds a list.
 */
@ConsistentCopyVisibility
public data class Condition private constructor(
    private val field: String,
    private val test: Test,
) {
    internal sealed interface Test {
        data class Equals(val text: String) : Test

        data class OneOf(val texts: List<String>) : Test

        data class Matches(val pattern: String) : Test

        data class Exists(val expected: Boolean) : Test
    }

    internal fun compile(limits: BacktrackLimits): CompiledCondition {
        val compiled =
            when (test) {
                is Test.Equals -> CompiledTest.Equals(test.text)
                is Test.OneOf -> {
                    if (test.texts.isEmpty()) throw invalidArgument("when.in", "")
                    CompiledTest.OneOf(test.texts)
                }
                is Test.Matches -> {
                    val backtracking = compileBacktracking(test.pattern, "when.matches", limits)
                    if (backtracking != null) {
                        CompiledTest.Backtracking(backtracking, limits.steps)
                    } else {
                        CompiledTest.Matches(compileRegex(test.pattern, "when.matches"))
                    }
                }
                is Test.Exists -> CompiledTest.Exists(test.expected)
            }
        return CompiledCondition(field, compiled)
    }

    public companion object {
        /** Holds when the text of `field` is `text`. */
        @JvmStatic
        public fun equals(
            field: String,
            text: String,
        ): Condition = Condition(field, Test.Equals(text))

        /** Holds when the text of `field` is one of `texts`. The build fails when `texts` is empty. */
        @JvmStatic
        public fun oneOf(
            field: String,
            texts: List<String>,
        ): Condition = Condition(field, Test.OneOf(texts.toList()))

        /**
         * Holds when `pattern` matches anywhere in the text of `field`. The
         * build fails when `pattern` is not a valid regular expression.
         */
        @JvmStatic
        public fun matches(
            field: String,
            pattern: String,
        ): Condition = Condition(field, Test.Matches(pattern))

        /** Holds when `field` is in the record, as a text or as a list. */
        @JvmStatic
        public fun exists(field: String): Condition = Condition(field, Test.Exists(true))

        /** Holds when `field` is not in the record. */
        @JvmStatic
        public fun absent(field: String): Condition = Condition(field, Test.Exists(false))
    }
}

internal sealed interface CompiledTest {
    class Equals(val text: String) : CompiledTest

    class OneOf(val texts: List<String>) : CompiledTest

    class Matches(val regex: RustRegex) : CompiledTest

    class Backtracking(val regex: BacktrackRegex, val steps: Long) : CompiledTest

    class Exists(val expected: Boolean) : CompiledTest
}

internal class CompiledCondition(
    private val field: String,
    private val test: CompiledTest,
) {
    fun holds(
        record: FieldRecord,
        recorder: Recorder,
    ): Boolean {
        val text = record.get(field)
        val holds =
            when {
                test is CompiledTest.Exists -> (text != null || record.getList(field) != null) == test.expected
                text == null -> false
                else ->
                    when (test) {
                        is CompiledTest.Equals -> text == test.text
                        is CompiledTest.OneOf -> text in test.texts
                        is CompiledTest.Matches -> test.regex.compiled.matcher(text).find()
                        is CompiledTest.Backtracking ->
                            test.regex.matcher(text, test.steps).find(0) == BacktrackMatcher.Result.MATCH
                        is CompiledTest.Exists -> false
                    }
            }
        recorder.condition(field, text, holds)
        return holds
    }
}
