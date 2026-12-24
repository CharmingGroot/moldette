package io.github.charminggroot.moldette.mapper

import com.google.re2j.Matcher
import io.github.charminggroot.moldette.core.Context
import io.github.charminggroot.moldette.core.FieldRecord
import io.github.charminggroot.moldette.core.TemplatePiece
import io.github.charminggroot.moldette.regex.BacktrackLimits
import io.github.charminggroot.moldette.regex.BacktrackMatcher
import io.github.charminggroot.moldette.regex.BacktrackRegex
import io.github.charminggroot.moldette.regex.RustRegex

/**
 * Rules that give several fields at once, added to a mapper with
 * [MapperSpec.Builder.classifier] (#320).
 *
 * A classifier reads one text and gives the values of the first of its rules
 * that applies, or its default values when none does. The rules of the mapper
 * read the values as fields of the record.
 */
@ConsistentCopyVisibility
public data class Classifier private constructor(
    private val source: Source,
    private val via: List<DeclaredOp>,
    internal val fields: List<String>,
    internal val rules: List<ClassifierRule>,
    internal val default: List<Pair<String, String>>,
) {
    /**
     * Reads the text of the source field `from` and gives values to `fields`.
     * The build fails when `fields` is empty or names a field twice, also in
     * another classifier of the mapper.
     */
    public constructor(from: String, fields: List<String>) : this(Source.Field(from), fields)

    private constructor(source: Source, fields: List<String>) : this(source, emptyList(), fields.toList(), emptyList(), emptyList())

    /**
     * Applies `ops` to the text before the patterns are matched. An op that
     * gives no value leaves the classifier without a text. The build fails for
     * a `splitAll`.
     */
    public fun withOps(ops: Ops): Classifier = copy(via = via + ops.declared)

    /** Adds a rule after those the classifier has. The build fails for a classifier without a rule. */
    public fun rule(rule: ClassifierRule): Classifier = copy(rules = rules + rule)

    /**
     * Gives `field` the text `value` when no rule applies. The build fails
     * when `field` is not one of the classifier or has a default already.
     */
    public fun default(
        field: String,
        value: String,
    ): Classifier = copy(default = default + (field to value))

    private fun checkValues(
        name: String,
        values: List<Pair<String, String>>,
    ) {
        values.forEachIndexed { i, (field, _) ->
            if (field !in fields || values.subList(0, i).any { it.first == field }) throw invalidArgument(name, field)
        }
    }

    internal fun compile(
        limits: BacktrackLimits,
        nextSlot: () -> Int,
    ): CompiledClassifier {
        val template = source.compile()
        if (via.any { it is DeclaredOp.SplitAll }) throw invalidArgument("split.index", "")
        val ops = via.map { it.compile(limits, nextSlot) }
        if (fields.isEmpty()) throw invalidArgument("classifier.fields", "")
        if (rules.isEmpty()) throw invalidArgument("classifier.rules", "")
        val compiled =
            rules.map { rule ->
                checkValues("classifier.values", rule.values)
                val backtracking = rule.pattern?.let { compileBacktracking(it, "classifier.pattern", limits) }
                val linear = if (backtracking == null) rule.pattern?.let { compileRegex(it, "classifier.pattern") } else null
                CompiledClassifier.Rule(linear, backtracking, rule.condition?.compile(limits, nextSlot), rule.values)
            }
        checkValues("classifier.default", default)
        return CompiledClassifier(this, source, template, ops, compiled, limits.steps)
    }

    public companion object {
        /** Reads the first of the source fields `from` that is present in the record. The build fails when `from` is empty. */
        @JvmStatic
        public fun coalesce(
            from: List<String>,
            fields: List<String>,
        ): Classifier = Classifier(Source.Coalesce(from.toList()), fields)

        /** Writes `template` as [Rule.template] does. */
        @JvmStatic
        public fun template(
            template: String,
            fields: List<String>,
        ): Classifier = Classifier(Source.Template(template), fields)
    }
}

/**
 * One rule of a [Classifier]: a pattern, a condition or both, and the values
 * it gives. It applies when all it has hold (#320).
 */
@ConsistentCopyVisibility
public data class ClassifierRule private constructor(
    internal val pattern: String?,
    internal val condition: Condition?,
    internal val values: List<Pair<String, String>>,
) {
    /**
     * Applies when `pattern` matches anywhere in the text of the classifier.
     * The build fails when `pattern` is not a valid regular expression.
     */
    public constructor(pattern: String) : this(pattern, null, emptyList())

    /**
     * Applies the rule only to a record for which `condition` holds as well.
     * It reads the fields of the record and not those of a classifier.
     */
    public fun `when`(condition: Condition): ClassifierRule = copy(condition = condition)

    /**
     * Gives `field` the text `value`. A field of the classifier without a
     * value of the rule is absent. The build fails when `field` is not one of
     * the classifier or has a value already.
     */
    public fun value(
        field: String,
        value: String,
    ): ClassifierRule = copy(values = values + (field to value))

    public companion object {
        /** Applies when `condition` holds, whatever the text is and also when there is none. */
        @JvmStatic
        public fun withoutPattern(condition: Condition): ClassifierRule = ClassifierRule(null, condition, emptyList())
    }
}

internal class CompiledClassifier(
    private val declared: Classifier,
    private val source: Source,
    private val template: List<TemplatePiece>,
    private val via: List<CompiledOp>,
    private val rules: List<Rule>,
    private val steps: Long,
) {
    /** At most one of [linear] and [backtracking] is set. */
    class Rule(
        val linear: RustRegex?,
        val backtracking: BacktrackRegex?,
        val condition: CompiledCondition?,
        val values: List<Pair<String, String>>,
    )

    override fun equals(other: Any?): Boolean = other is CompiledClassifier && declared == other.declared

    override fun hashCode(): Int = declared.hashCode()

    /** In the order [Classifier.compile] numbers the ops. */
    fun matchers(): List<Matcher> =
        (via + rules.flatMap { it.condition?.ops().orEmpty() }).filterIsInstance<CompiledOp.Extract>().map { it.matcher() }

    /** Adds the values for `record` to `classified`. */
    fun run(
        record: FieldRecord,
        context: Context,
        classified: FieldRecord,
        recorder: Recorder,
        scratch: MapScratch?,
    ) {
        recorder.classifier()
        val fields = Fields(record, null)
        val read = source.read(template, fields, false, recorder)
        val text = (read as? Read.Text)?.let { applyOps(via, it.text, context, recorder, scratch) { return@let null } }
        val rule = firstRule(text, fields, context, recorder, scratch)
        val values =
            when (rule) {
                OUT_OF_STEPS -> emptyList()
                NONE -> declared.default
                else -> rules[rule].values
            }
        recorder.classified(rule.takeIf { it >= 0 }, values)
        for ((field, value) in values) classified.insert(field, value)
    }

    /** The position of the first rule that applies, [NONE], or [OUT_OF_STEPS] when the patterns need more steps than the limit. */
    private fun firstRule(
        text: String?,
        fields: Fields,
        context: Context,
        recorder: Recorder,
        scratch: MapScratch?,
    ): Int {
        var left = steps
        rules.forEachIndexed { i, rule ->
            val matches =
                when {
                    rule.linear != null -> text != null && rule.linear.compiled.matcher(text).find()
                    rule.backtracking == null -> true
                    text == null -> false
                    else -> {
                        val matcher = rule.backtracking.matcher(text, left)
                        val result = matcher.find(0)
                        if (result == BacktrackMatcher.Result.OUT_OF_STEPS) return OUT_OF_STEPS
                        left = matcher.steps
                        result == BacktrackMatcher.Result.MATCH
                    }
                }
            if (matches && (rule.condition == null || rule.condition.holds(i, fields, context, recorder, scratch))) return i
        }
        return NONE
    }

    private companion object {
        const val NONE = -1
        const val OUT_OF_STEPS = -2
    }
}
