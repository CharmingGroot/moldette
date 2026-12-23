package io.github.charminggroot.moldette.mapper

import io.github.charminggroot.moldette.core.Context
import io.github.charminggroot.moldette.core.FieldRecord
import io.github.charminggroot.moldette.core.Type
import io.github.charminggroot.moldette.core.Value
import io.github.charminggroot.moldette.regex.BacktrackLimits
import io.github.charminggroot.moldette.regex.BacktrackMatcher
import io.github.charminggroot.moldette.regex.BacktrackRegex
import io.github.charminggroot.moldette.regex.RustRegex

/**
 * A test on one source field, or several conditions, that decides whether a
 * rule applies, added to the rule with [Rule.when] (#309, #318).
 *
 * A test on the text of the field does not hold for a record without the
 * field, nor for a field that holds a list.
 */
@ConsistentCopyVisibility
public data class Condition private constructor(
    private val kind: Kind,
) {
    internal sealed interface Kind {
        data class Tested(val field: String, val via: List<DeclaredOp>, val test: Test) : Kind

        data class All(val conditions: List<Condition>) : Kind

        data class Any(val conditions: List<Condition>) : Kind

        /** Ops on a condition that tests no text, which fails the build. */
        data object WithoutText : Kind
    }

    internal sealed interface Test {
        data class Equals(val text: String) : Test

        data class OneOf(val texts: List<String>) : Test

        data class Matches(val pattern: String) : Test

        data class Exists(val expected: Boolean) : Test

        data class Compare(val comparison: Comparison, val number: String) : Test
    }

    /**
     * Tests the text of the field after `ops`, such as the number that
     * `extract` takes from it. A test does not hold when an op gives no value.
     * The build fails for a condition that does not test a text and for a
     * `splitAll` (#318).
     */
    public fun withOps(ops: Ops): Condition =
        if (kind is Kind.Tested && kind.test !is Test.Exists) {
            Condition(kind.copy(via = ops.declared))
        } else {
            Condition(Kind.WithoutText)
        }

    internal fun compile(
        limits: BacktrackLimits,
        nextSlot: () -> Int,
    ): CompiledCondition {
        fun list(
            name: String,
            conditions: List<Condition>,
        ): List<CompiledCondition> {
            if (conditions.isEmpty()) throw invalidArgument(name, "")
            return conditions.map { it.compile(limits, nextSlot) }
        }
        return when (kind) {
            is Kind.All -> CompiledCondition.All(list("when.all", kind.conditions))
            is Kind.Any -> CompiledCondition.Any(list("when.any", kind.conditions))
            Kind.WithoutText -> throw invalidArgument("when.via", "")
            is Kind.Tested -> {
                if (kind.via.any { it is DeclaredOp.SplitAll }) throw invalidArgument("split.index", "")
                CompiledCondition.Tested(kind.field, kind.via.map { it.compile(limits, nextSlot) }, compile(kind.test, limits))
            }
        }
    }

    private fun compile(
        test: Test,
        limits: BacktrackLimits,
    ): CompiledTest =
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
            is Test.Compare -> {
                val number = number(test.number) ?: throw invalidArgument("when.${test.comparison.key}", test.number)
                CompiledTest.Compare(test.comparison, number)
            }
        }

    public companion object {
        /** Holds when the text of `field` is `text`. */
        @JvmStatic
        public fun equals(
            field: String,
            text: String,
        ): Condition = tested(field, Test.Equals(text))

        /** Holds when the text of `field` is one of `texts`. The build fails when `texts` is empty. */
        @JvmStatic
        public fun oneOf(
            field: String,
            texts: List<String>,
        ): Condition = tested(field, Test.OneOf(texts.toList()))

        /**
         * Holds when `pattern` matches anywhere in the text of `field`. The
         * build fails when `pattern` is not a valid regular expression.
         */
        @JvmStatic
        public fun matches(
            field: String,
            pattern: String,
        ): Condition = tested(field, Test.Matches(pattern))

        /** Holds when `field` is in the record, as a text or as a list. */
        @JvmStatic
        public fun exists(field: String): Condition = tested(field, Test.Exists(true))

        /** Holds when `field` is not in the record. */
        @JvmStatic
        public fun absent(field: String): Condition = tested(field, Test.Exists(false))

        /**
         * Holds when the text of `field` is a number that compares with
         * `number` as `comparison` says, such as greater than it. A number is
         * a text a field of the type `float` takes; two integers are compared
         * exactly. The build fails when `number` is not one (#318).
         */
        @JvmStatic
        public fun compare(
            field: String,
            comparison: Comparison,
            number: String,
        ): Condition = tested(field, Test.Compare(comparison, number))

        /**
         * Holds when each of `conditions` does; the first that does not ends
         * the tests. The build fails when `conditions` is empty (#318).
         */
        @JvmStatic
        public fun all(conditions: List<Condition>): Condition = Condition(Kind.All(conditions.toList()))

        /**
         * Holds when one of `conditions` does, which ends the tests. The build
         * fails when `conditions` is empty (#318).
         */
        @JvmStatic
        public fun any(conditions: List<Condition>): Condition = Condition(Kind.Any(conditions.toList()))

        private fun tested(
            field: String,
            test: Test,
        ): Condition = Condition(Kind.Tested(field, emptyList(), test))
    }
}

/** How a number is compared with the one of a condition. */
public enum class Comparison(
    /** The key of the comparison in a configuration. */
    public val key: String,
) {
    GREATER("gt"),
    GREATER_OR_EQUAL("gte"),
    LESS("lt"),
    LESS_OR_EQUAL("lte"),
    ;

    internal fun holds(ordering: Int): Boolean =
        when (this) {
            GREATER -> ordering > 0
            GREATER_OR_EQUAL -> ordering >= 0
            LESS -> ordering < 0
            LESS_OR_EQUAL -> ordering <= 0
        }
}

/** The number a text gives, as the types `int` and `float` read it. */
private fun number(text: String): Value? = coerce(text, Type.INT) ?: coerce(text, Type.FLOAT)

/** Whether a condition takes `text` as a number. Used by `config`; not part of the stable API (#318). */
public fun isNumber(text: String): Boolean = number(text) != null

private fun compare(
    a: Value,
    b: Value,
): Int {
    if (a is Value.Int && b is Value.Int) return a.value.compareTo(b.value)
    val x = double(a)
    val y = double(b)
    // Double.compareTo tells -0.0 from 0.0.
    return if (x == y) 0 else x.compareTo(y)
}

private fun double(number: Value): Double =
    when (number) {
        is Value.Int -> number.value.toDouble()
        is Value.Float -> number.value
        else -> Double.NaN
    }

internal sealed interface CompiledTest {
    class Equals(val text: String) : CompiledTest

    class OneOf(val texts: List<String>) : CompiledTest

    class Matches(val regex: RustRegex) : CompiledTest

    class Backtracking(val regex: BacktrackRegex, val steps: Long) : CompiledTest

    class Exists(val expected: Boolean) : CompiledTest

    class Compare(val comparison: Comparison, val number: Value) : CompiledTest

    /** Whether the test holds for the text of a field that is in the record. */
    fun holds(text: String): Boolean =
        when (this) {
            is Equals -> text == this.text
            is OneOf -> text in texts
            is Matches -> regex.compiled.matcher(text).find()
            is Backtracking -> regex.matcher(text, steps).find(0) == BacktrackMatcher.Result.MATCH
            is Exists -> expected
            is Compare -> number(text)?.let { comparison.holds(compare(it, number)) } ?: false
        }
}

internal sealed interface CompiledCondition {
    class Tested(val field: String, val via: List<CompiledOp>, val test: CompiledTest) : CompiledCondition

    class All(val conditions: List<CompiledCondition>) : CompiledCondition

    class Any(val conditions: List<CompiledCondition>) : CompiledCondition

    /** The ops of the condition in the order [Condition.compile] numbers them. */
    fun ops(): List<CompiledOp> =
        when (this) {
            is Tested -> via
            is All -> conditions.flatMap { it.ops() }
            is Any -> conditions.flatMap { it.ops() }
        }

    /** Tests the condition of the rule at `rule` among those of its field. */
    fun holds(
        rule: Int,
        record: FieldRecord,
        context: Context,
        recorder: Recorder,
        scratch: MapScratch?,
    ): Boolean =
        when (this) {
            is All -> conditions.all { it.holds(rule, record, context, recorder, scratch) }
            is Any -> conditions.any { it.holds(rule, record, context, recorder, scratch) }
            is Tested -> {
                val text = record.get(field)
                recorder.condition(rule, field, text)
                val holds =
                    if (test is CompiledTest.Exists) {
                        (text != null || record.getList(field) != null) == test.expected
                    } else {
                        text?.let { applyOps(via, it, context, recorder, scratch) }?.let(test::holds) ?: false
                    }
                recorder.tested(holds)
                holds
            }
        }
}
