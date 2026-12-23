package io.github.charminggroot.moldette.mapper

import io.github.charminggroot.moldette.core.Context
import io.github.charminggroot.moldette.core.Explain
import io.github.charminggroot.moldette.core.FieldRecord
import io.github.charminggroot.moldette.core.Mapped
import io.github.charminggroot.moldette.core.OutputSchema
import io.github.charminggroot.moldette.core.SpecException
import io.github.charminggroot.moldette.core.validateFieldNames
import io.github.charminggroot.moldette.regex.BacktrackLimits

/**
 * Rules for every field of an output schema, validated and immutable.
 *
 * A schema field without a rule reads the source field of the same name,
 * unless the spec was built with [Builder.explicitRules].
 */
@ConsistentCopyVisibility
public data class MapperSpec private constructor(
    public val schema: OutputSchema,
    private val classifiers: List<CompiledClassifier>,
    private val rules: List<List<CompiledRule>>,
    private val limits: BacktrackLimits,
) {
    /** Maps one record with an empty [Context]. */
    public fun map(record: FieldRecord): Mapped = mapWith(record, Context())

    /** Maps one record like [map] with what `context` tells about it. */
    public fun mapWith(
        record: FieldRecord,
        context: Context,
    ): Mapped = run(record, context, Discard, null)

    /** The matchers [mapWithScratch] reuses. Used by `Pipeline`; not part of the stable API (#223). */
    public fun scratch(): MapScratch = 
        MapScratch(classifiers.flatMap { it.matchers() } + rules.flatMap { ofField -> ofField.flatMap { it.matchers() } })

    /**
     * Maps one record like [mapWith], reusing the matchers of `scratch`, which
     * comes from [scratch] of this spec. Used by `Pipeline`; not part of the
     * stable API (#223).
     */
    public fun mapWithScratch(
        record: FieldRecord,
        context: Context,
        scratch: MapScratch,
    ): Mapped = run(record, context, Discard, scratch)

    /**
     * Maps one record like [map] and records, for each field, the sources
     * read, the output of each op and the converted value.
     */
    public fun explain(record: FieldRecord): Pair<Mapped, Explain> = explainWith(record, Context())

    /** Explains one record like [explain] with what `context` tells about it. */
    public fun explainWith(
        record: FieldRecord,
        context: Context,
    ): Pair<Mapped, Explain> {
        val recorder = ExplainRecorder(schema)
        val mapped = run(record, context, recorder, null)
        return mapped to recorder.finish()
    }

    internal fun run(
        record: FieldRecord,
        context: Context,
        recorder: Recorder,
        scratch: MapScratch?,
    ): Mapped {
        val classified = if (classifiers.isEmpty()) null else FieldRecord()
        if (classified != null) {
            for (classifier in classifiers) classifier.run(record, context, classified, recorder, scratch)
        }
        val fields = Fields(record, classified)
        val mapped = Mapped()
        for ((field, ofField) in schema.fields.zip(rules)) {
            recorder.field(field.name)
            ofField.withIndex().firstOrNull { (i, rule) -> rule.applies(i, fields, context, recorder, scratch) }?.value?.run(field, fields, context, mapped, recorder, scratch)
        }
        return mapped
    }

    public class Builder internal constructor(
        private val schema: OutputSchema,
    ) {
        private val classifiers = ArrayList<Classifier>()
        private val rules = ArrayList<Rule>()
        private var explicitRules = false
        private var limits = BacktrackLimits()

        /**
         * Adds a classifier, whose fields the rules read like those of the
         * record. A field of the record with the same name is not read when
         * the classifier gives a value (#320).
         */
        public fun classifier(classifier: Classifier): Builder = apply { classifiers.add(classifier) }

        public fun rule(rule: Rule): Builder = apply { rules.add(rule) }

        /**
         * Leaves a schema field without a rule absent instead of reading the
         * source field of the same name. The field is not reported as
         * emptied, and [MapperSpec.explain] records it with no reads.
         */
        public fun explicitRules(): Builder = apply { explicitRules = true }

        /**
         * Accepts `extract`, `replace` and `classify` patterns, and those of
         * conditions and classifiers, with look-around, backreferences,
         * atomic groups or possessive repetitions, which may take `steps`
         * steps each time the op or the classifier runs or the condition is
         * tested. An op or a classifier that needs more gives no value, and a
         * condition that needs more does not hold. 0, the default, rejects
         * such patterns (#196).
         */
        public fun backtrackSteps(steps: Long): Builder = apply { limits = limits.copy(steps = steps) }

        /**
         * Fails a pattern that needs backtracking and whose compiled form is
         * larger than `bytes`; 10 MiB by default. RE2/J has its own limits
         * for the other patterns.
         */
        public fun regexSizeLimit(bytes: Long): Builder = apply { limits = limits.copy(size = bytes) }

        /**
         * Fails when a rule targets a field missing from the schema or
         * follows a rule of the same field that has no condition, when two
         * classifiers give the same field, or when an argument of an op, a
         * condition or a classifier is not valid.
         *
         * @throws SpecException
         */
        public fun build(): MapperSpec {
            for ((i, rule) in rules.withIndex()) {
                if (schema.field(rule.target) == null) throw SpecException.UnknownField(rule.target)
                if (rules.subList(0, i).any { it.target == rule.target && it.condition == null }) {
                    throw SpecException.DuplicateRule(rule.target)
                }
            }
            validateFieldNames(classifiers.flatMap { it.fields })
            var slots = 0
            val nextSlot = { slots++ }
            val compiledClassifiers = classifiers.map { it.compile(limits, nextSlot) }
            val compiled =
                schema.fields.map { field ->
                    val ofField = rules.filter { it.target == field.name }
                    val declared = if (ofField.isEmpty() && !explicitRules) listOf(Rule(field.name, field.name)) else ofField
                    declared.map { it.compile(field, limits, nextSlot) }
                }
            return MapperSpec(schema, compiledClassifiers, compiled, limits)
        }
    }

    public companion object {
        @JvmStatic
        public fun builder(schema: OutputSchema): Builder = Builder(schema)
    }
}
