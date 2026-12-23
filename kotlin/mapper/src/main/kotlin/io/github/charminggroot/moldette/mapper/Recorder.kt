package io.github.charminggroot.moldette.mapper

import io.github.charminggroot.moldette.core.Explain
import io.github.charminggroot.moldette.core.ExplainClassifier
import io.github.charminggroot.moldette.core.ExplainCondition
import io.github.charminggroot.moldette.core.ExplainField
import io.github.charminggroot.moldette.core.ExplainRead
import io.github.charminggroot.moldette.core.ExplainSource
import io.github.charminggroot.moldette.core.ExplainStep
import io.github.charminggroot.moldette.core.OutputSchema
import io.github.charminggroot.moldette.core.Value

// One execution path for map and explain; see #39.
internal interface Recorder {
    /** Starts a classifier; the tests, reads and steps that follow belong to it until [classified] (#320). */
    fun classifier()

    /** Ends a classifier with the position of the rule that applies and the values given. */
    fun classified(
        rule: Int?,
        values: List<Pair<String, String>>,
    )

    fun field(name: String)

    /**
     * Starts a test on `field` in the condition of the rule at `rule` among
     * those of the output field or the classifier; the steps that follow belong to it until
     * [tested] (#309, #318).
     */
    fun condition(
        rule: Int,
        field: String,
        text: String?,
    )

    fun tested(holds: Boolean)

    fun read(
        field: String,
        text: String?,
    )

    fun constant(value: String)

    /** Records the text a `template` writes from the reads before it (#209). */
    fun template(
        template: String,
        text: String,
    )

    /** Names the source of a list read from a record list; the item reads that follow come from it (#150). */
    fun items(field: String)

    /** Starts the read of the item at `index` of a list field (#150). */
    fun element(
        index: Int,
        text: String,
    )

    fun step(
        op: CompiledOp,
        output: String?,
    )

    fun coerced(value: Value?)
}

internal object Discard : Recorder {
    override fun classifier() {}

    override fun classified(
        rule: Int?,
        values: List<Pair<String, String>>,
    ) {}

    override fun field(name: String) {}

    override fun condition(
        rule: Int,
        field: String,
        text: String?,
    ) {}

    override fun tested(holds: Boolean) {}

    override fun read(
        field: String,
        text: String?,
    ) {}

    override fun constant(value: String) {}

    override fun template(
        template: String,
        text: String,
    ) {}

    override fun items(field: String) {}

    override fun element(
        index: Int,
        text: String,
    ) {}

    override fun step(
        op: CompiledOp,
        output: String?,
    ) {}

    override fun coerced(value: Value?) {}
}

internal class ExplainRecorder(
    schema: OutputSchema,
) : Recorder {
    private val explain = Explain(schema.name, schema.version)
    private var classifier: ExplainClassifier? = null
    private var field: ExplainField? = null
    private var condition: ExplainCondition? = null
    private var read: ExplainRead? = null
    private var source: ExplainSource? = null

    fun finish(): Explain {
        closeField()
        return explain
    }

    private fun openRead(read: ExplainRead) {
        closeRead()
        this.read = read
    }

    private fun closeRead() {
        val current = read ?: return
        classifier?.push(current) ?: field?.push(current)
        read = null
    }

    private fun closeField() {
        closeRead()
        field?.let(explain::push)
        field = null
    }

    override fun classifier() {
        classifier = ExplainClassifier()
    }

    override fun classified(
        rule: Int?,
        values: List<Pair<String, String>>,
    ) {
        closeRead()
        val current = classifier ?: return
        current.setRule(rule)
        for ((field, text) in values) current.pushValue(field, text)
        explain.pushClassifier(current)
        classifier = null
    }

    override fun field(name: String) {
        closeField()
        field = ExplainField(name)
    }

    override fun condition(
        rule: Int,
        field: String,
        text: String?,
    ) {
        condition = ExplainCondition(rule, field, text)
    }

    override fun tested(holds: Boolean) {
        val current = condition ?: return
        current.setHolds(holds)
        classifier?.pushCondition(current) ?: field?.pushCondition(current)
        condition = null
    }

    override fun read(
        field: String,
        text: String?,
    ) {
        val source = ExplainSource.Field(field)
        this.source = source
        openRead(ExplainRead(source, text))
    }

    override fun constant(value: String) {
        source = ExplainSource.Constant
        openRead(ExplainRead(ExplainSource.Constant, value))
    }

    override fun template(
        template: String,
        text: String,
    ) {
        val source = ExplainSource.Template(template)
        this.source = source
        openRead(ExplainRead(source, text))
    }

    override fun items(field: String) {
        closeRead()
        source = ExplainSource.Field(field)
    }

    override fun element(
        index: Int,
        text: String,
    ) {
        source?.let { openRead(ExplainRead.withElement(it, text, index)) }
    }

    override fun step(
        op: CompiledOp,
        output: String?,
    ) {
        val step = ExplainStep(op.name, output)
        condition?.push(step) ?: read?.push(step)
    }

    override fun coerced(value: Value?) {
        if (value != null) read?.setValue(value)
    }
}
