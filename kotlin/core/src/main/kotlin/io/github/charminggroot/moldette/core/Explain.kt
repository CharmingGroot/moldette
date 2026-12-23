package io.github.charminggroot.moldette.core

import java.util.Collections

/**
 * How each output field of one record got its value, with the name and
 * version of the output schema (#39).
 */
@ConsistentCopyVisibility
public data class Explain private constructor(
    public val schema: String,
    public val version: Long,
    private val classifierList: MutableList<ExplainClassifier>,
    private val fieldList: MutableList<ExplainField>,
) {
    /** @throws IllegalArgumentException when `version` is not an unsigned 32-bit number. */
    public constructor(schema: String, version: Long) : this(schema, version, ArrayList(), ArrayList()) {
        requireVersion(version)
    }

    public fun pushClassifier(classifier: ExplainClassifier) {
        classifierList.add(classifier)
    }

    public fun push(field: ExplainField) {
        fieldList.add(field)
    }

    /** The classifiers of the mapper in the order they ran (#320). */
    public val classifiers: List<ExplainClassifier>
        get() = Collections.unmodifiableList(classifierList)

    /** Fields in output schema order. */
    public val fields: List<ExplainField>
        get() = Collections.unmodifiableList(fieldList)

    public fun field(name: String): ExplainField? = fieldList.find { it.name == name }
}

/**
 * How a classifier chose its values: the reads of its text, the tests of the
 * conditions of its rules, the rule that applies and the values given (#320).
 */
@ConsistentCopyVisibility
public data class ExplainClassifier private constructor(
    private val conditionList: MutableList<ExplainCondition>,
    private val readList: MutableList<ExplainRead>,
    private var applied: Int?,
    private val valueList: MutableList<Pair<String, String>>,
) {
    public constructor() : this(ArrayList(), ArrayList(), null, ArrayList())

    public fun push(read: ExplainRead) {
        readList.add(read)
    }

    public fun pushCondition(condition: ExplainCondition) {
        conditionList.add(condition)
    }

    public fun setRule(rule: Int?) {
        applied = rule
    }

    public fun pushValue(
        field: String,
        text: String,
    ) {
        valueList.add(field to text)
    }

    /**
     * The tests of the conditions of the rules, in the order they were made. A
     * rule whose pattern does not match is not tested.
     */
    public val conditions: List<ExplainCondition>
        get() = Collections.unmodifiableList(conditionList)

    /** The reads of the text, whose steps are the ops applied to it. They have no value. */
    public val reads: List<ExplainRead>
        get() = Collections.unmodifiableList(readList)

    /**
     * The position of the rule that applies among the rules of the
     * classifier, counted from zero, or `null` when none does.
     */
    public val rule: Int?
        get() = applied

    /**
     * The fields given, each with its text: the values of the rule, or the
     * default values when none applies.
     */
    public val values: List<Pair<String, String>>
        get() = Collections.unmodifiableList(valueList)
}

/** The conditions tested and the reads made for one output field, in the order they were tried. */
@ConsistentCopyVisibility
public data class ExplainField private constructor(
    public val name: String,
    private val conditionList: MutableList<ExplainCondition>,
    private val readList: MutableList<ExplainRead>,
) {
    public constructor(name: String) : this(name, ArrayList(), ArrayList())

    public fun push(read: ExplainRead) {
        readList.add(read)
    }

    public fun pushCondition(condition: ExplainCondition) {
        conditionList.add(condition)
    }

    /**
     * The tests of the conditions of each rule tried for the field, in the
     * order they were made. The reads are those of the rule whose condition
     * holds, or of a rule without a condition that follows them (#309). A
     * test that `all` or `any` did not need is not listed (#318).
     */
    public val conditions: List<ExplainCondition>
        get() = Collections.unmodifiableList(conditionList)

    public val reads: List<ExplainRead>
        get() = Collections.unmodifiableList(readList)
}

/**
 * A test in the condition of one rule: the source field it tests, the text
 * found there, the output of each op applied to it and whether the test holds
 * (#309).
 */
@ConsistentCopyVisibility
public data class ExplainCondition private constructor(
    /** The position of the rule among the rules of its field or classifier, counted from zero (#318). */
    public val rule: Int,
    public val field: String,
    /** The text of the field, or `null` when the record has no text for it. */
    public val text: String?,
    private val stepList: MutableList<ExplainStep>,
    private var isMet: Boolean,
) {
    /** A test that does not hold and has no steps yet. */
    public constructor(rule: Int, field: String, text: String?) : this(rule, field, text, ArrayList(), false)

    public fun push(step: ExplainStep) {
        stepList.add(step)
    }

    public fun setHolds(holds: Boolean) {
        isMet = holds
    }

    public val steps: List<ExplainStep>
        get() = Collections.unmodifiableList(stepList)

    public val holds: Boolean
        get() = isMet
}

/**
 * One source read: the text found, the output of each op applied to it and
 * the converted value.
 */
@ConsistentCopyVisibility
public data class ExplainRead private constructor(
    public val source: ExplainSource,
    /** The position of the list item this read converts, or `null` for a read of the source text. */
    public val element: Int?,
    /** The text read, or `null` when the source field is not in the record. */
    public val text: String?,
    private val stepList: MutableList<ExplainStep>,
    private var converted: Value?,
) {
    public constructor(source: ExplainSource, text: String?) : this(source, null, text, ArrayList(), null)

    public fun push(step: ExplainStep) {
        stepList.add(step)
    }

    public fun setValue(value: Value) {
        converted = value
    }

    public val steps: List<ExplainStep>
        get() = Collections.unmodifiableList(stepList)

    /**
     * The value converted to the field's schema type, or `null` when no text
     * was read, an op yielded no text, the conversion failed or, for a list
     * field, the text was split into item reads.
     */
    public val value: Value?
        get() = converted

    public companion object {
        /** A read of the item at `element` of a list field (#150). */
        @JvmStatic
        public fun withElement(source: ExplainSource, text: String, element: Int): ExplainRead =
            ExplainRead(source, element, text, ArrayList(), null)
    }
}

/** Where a read takes its text from. */
public sealed interface ExplainSource {
    public data class Field(public val name: String) : ExplainSource

    public data object Constant : ExplainSource

    /** The text a `template` writes from the fields read before it (#209). */
    public data class Template(public val template: String) : ExplainSource
}

/** The output of one op, or `null` when the op could not handle its input. */
public data class ExplainStep(
    public val op: String,
    public val output: String?,
)
