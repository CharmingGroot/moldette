package io.github.charminggroot.moldette.mapper

import com.google.re2j.Matcher
import io.github.charminggroot.moldette.core.Context
import io.github.charminggroot.moldette.core.EmptiedField
import io.github.charminggroot.moldette.core.Field
import io.github.charminggroot.moldette.core.Mapped
import io.github.charminggroot.moldette.core.TemplatePiece
import io.github.charminggroot.moldette.core.Type
import io.github.charminggroot.moldette.core.Value
import io.github.charminggroot.moldette.regex.BacktrackLimits

/**
 * Where one output field takes its value from, and the ops applied to it.
 *
 * Ops run on the text of the source in the order they are added, before the
 * text is converted to the field's schema type. An op that cannot handle its
 * input leaves the value absent (#5).
 */
@ConsistentCopyVisibility
public data class Rule private constructor(
    internal val target: String,
    internal val candidates: List<Candidate>,
    internal val fallback: String?,
    internal val via: List<DeclaredOp>,
    internal val default: String?,
    internal val condition: Condition?,
) : OpMethods<Rule>() {
    /** Reads the output field `target` from the source field `from`. */
    public constructor(target: String, from: String) : this(target, listOf(Candidate(from)), null, emptyList(), null, null)

    /** Reads the source field `from` when the primary source yields no value. The ops of the rule run on it as well. */
    public fun fallback(from: String): Rule = copy(fallback = from)

    /**
     * Takes `value` when no source text is read, without running the ops. A
     * text the ops or the conversion reject still leaves the field emptied
     * (#95). The build fails when `value` does not convert to the field's
     * schema type.
     */
    public fun default(value: String): Rule = copy(default = value)

    /**
     * Applies the rule only to a record for which `condition` holds. A field
     * takes the first of its rules, in the order they are added, that has no
     * condition or whose condition holds, and has no value when none applies
     * (#309).
     */
    public fun `when`(condition: Condition): Rule = copy(condition = condition)

    /** Adds the ops of `ops` after those the rule has. */
    public fun withOps(ops: Ops): Rule = copy(via = via + ops.declared)

    override fun push(op: DeclaredOp): Rule = copy(via = via + op)

    internal fun compile(
        field: Field,
        limits: BacktrackLimits,
        nextSlot: () -> Int,
    ): CompiledRule {
        val compiledCondition = condition?.compile(limits, nextSlot)
        if (candidates.isEmpty()) throw invalidArgument("candidates", "")
        val candidates = candidates + listOfNotNull(fallback?.let(::Candidate))
        val templates = candidates.map { it.source.compile() }
        if (default != null && (field.isList || coerce(default, field.type) == null)) {
            throw invalidArgument("default", default)
        }
        val listOp = listOpOf(via, field)
        val own =
            candidates.map { candidate ->
                val ownListOp = listOpOf(candidate.via, field)
                if (ownListOp != null && listOp != null) throw invalidArgument("split.index", "")
                candidate.via.map { it.compile(limits, nextSlot) } to (ownListOp ?: listOp?.plus(candidate.via.size))
            }
        val shared = via.map { it.compile(limits, nextSlot) }
        val sources =
            candidates.indices.map { i ->
                val (ops, position) = own[i]
                CompiledCandidate(candidates[i].source, templates[i], ops + shared, position)
            }
        return CompiledRule(this, compiledCondition, sources, own.flatMap { it.first } + shared)
    }

    public companion object {
        /** Reads the first of the source fields `from` that is present in the record. The build fails when `from` is empty. */
        @JvmStatic
        public fun coalesce(
            target: String,
            from: List<String>,
        ): Rule = withSource(target, Source.Coalesce(from.toList()))

        /** Takes `value` without reading the record. */
        @JvmStatic
        public fun constant(
            target: String,
            value: String,
        ): Rule = withSource(target, Source.Const(value))

        /**
         * Writes `template`, where `{name}` is the text of the source field
         * `name` and `{{` and `}}` are braces. When a field it names is not in
         * the record, no source text is read, as for an absent `from`. The
         * build fails when a `{` is not closed, a name is empty or a `}` stands
         * alone (#209).
         */
        @JvmStatic
        public fun template(
            target: String,
            template: String,
        ): Rule = withSource(target, Source.Template(template))

        /**
         * Takes the value of the first of `candidates` that gives one after its
         * ops, those of the rule and the conversion to the field's schema type.
         * The ops of the rule run after those of the candidate. The build fails
         * when `candidates` is empty (#331).
         */
        @JvmStatic
        public fun candidates(
            target: String,
            candidates: List<Candidate>,
        ): Rule = Rule(target, candidates.toList(), null, emptyList(), null, null)

        private fun withSource(
            target: String,
            source: Source,
        ): Rule = candidates(target, listOf(Candidate.of(source)))
    }
}

/** One of the sources a rule tries in order, with its own ops (#331). */
@ConsistentCopyVisibility
public data class Candidate private constructor(
    internal val source: Source,
    internal val via: List<DeclaredOp>,
) : OpMethods<Candidate>() {
    /** Reads the source field `from`. */
    public constructor(from: String) : this(Source.Field(from), emptyList())

    /** Adds the ops of `ops` after those the candidate has. */
    public fun withOps(ops: Ops): Candidate = copy(via = via + ops.declared)

    override fun push(op: DeclaredOp): Candidate = copy(via = via + op)

    public companion object {
        /** Writes `template` as [Rule.template] does. */
        @JvmStatic
        public fun template(template: String): Candidate = of(Source.Template(template))

        internal fun of(source: Source): Candidate = Candidate(source, emptyList())
    }
}

/** The position of the op that splits the text into the items of `field`. */
private fun listOpOf(
    via: List<DeclaredOp>,
    field: Field,
): Int? {
    val listOps = via.indices.filter { via[it] is DeclaredOp.SplitAll }
    if (listOps.size > (if (field.isList) 1 else 0)) throw invalidArgument("split.index", "")
    return listOps.firstOrNull()
}

/** A source with its ops followed by those of its rule. */
internal class CompiledCandidate(
    val source: Source,
    val template: List<TemplatePiece>,
    val via: List<CompiledOp>,
    val listOp: Int?,
)

private const val BY_TYPE = "type"
private const val BY_MAX_ITEMS = "max_items"

/** What a source that reads a text gives its field, with the causes [EmptiedField.by] names. */
private sealed interface Outcome {
    class Filled(
        val value: Value,
        val failedItems: List<Pair<Int, String>> = emptyList(),
    ) : Outcome

    class Absent(
        val by: String,
    ) : Outcome
}

internal class CompiledRule(
    private val declared: Rule,
    private val condition: CompiledCondition?,
    /** The sources in the order they are tried, with the fallback last. */
    private val candidates: List<CompiledCandidate>,
    private val ops: List<CompiledOp>,
) {
    override fun equals(other: Any?): Boolean = other is CompiledRule && declared == other.declared

    override fun hashCode(): Int = declared.hashCode()

    /** In the order [Rule.compile] numbers the ops: those of the condition, the candidates and the rule. */
    fun matchers(): List<Matcher> =
        (condition?.ops().orEmpty() + ops).filterIsInstance<CompiledOp.Extract>().map { it.matcher() }

    fun applies(
        position: Int,
        fields: Fields,
        context: Context,
        recorder: Recorder,
        scratch: MapScratch?,
    ): Boolean = condition == null || condition.holds(position, fields, context, recorder, scratch)

    fun run(
        field: Field,
        fields: Fields,
        context: Context,
        mapped: Mapped,
        recorder: Recorder,
        scratch: MapScratch?,
    ) {
        val list = field.isList
        var outcome: Outcome? = null
        for (candidate in candidates) {
            val read = candidate.source.read(candidate.template, fields, list, recorder) ?: continue
            outcome = convert(candidate, read, field, context, recorder, scratch)
            if (outcome is Outcome.Filled) break
        }
        val default = declared.default
        if (outcome == null && default != null) {
            recorder.constant(default)
            val converted = coerce(default, field.type)
            recorder.coerced(converted)
            outcome = converted?.let { Outcome.Filled(it) }
        }
        when (outcome) {
            is Outcome.Filled -> {
                for ((index, by) in outcome.failedItems) mapped.markEmptied("${field.name}[$index]", by)
                mapped.insert(field.name, outcome.value)
            }
            is Outcome.Absent -> mapped.markEmptied(field.name, outcome.by)
            null -> {}
        }
    }

    private fun convert(
        candidate: CompiledCandidate,
        read: Read,
        field: Field,
        context: Context,
        recorder: Recorder,
        scratch: MapScratch?,
    ): Outcome {
        val via = candidate.via
        val listOp = candidate.listOp
        val limit = field.itemLimit
        if (limit == null) {
            if (read !is Read.Text) return Outcome.Absent(BY_TYPE)
            return Outcome.Filled(convertText(via, read.text, field.type, context, recorder, scratch) { return Outcome.Absent(it) })
        }
        val items: List<String>
        val perItem: List<CompiledOp>
        when (read) {
            is Read.Items -> {
                items = read.items
                perItem = via
            }
            is Read.Text -> {
                val leading = if (listOp != null) via.subList(0, listOp) else emptyList()
                val op = listOp?.let { via[it] }
                perItem = if (listOp != null) via.subList(listOp + 1, via.size) else via
                val text = applyOps(leading, read.text, context, recorder, scratch) { return Outcome.Absent(it.name) }
                items = items(text, op)
            }
        }
        if (items.size > limit) return Outcome.Absent(BY_MAX_ITEMS)
        val values = ArrayList<Value>(items.size)
        val failed = ArrayList<Pair<Int, String>>()
        for ((index, item) in items.withIndex()) {
            recorder.element(index, item)
            val value =
                convertText(perItem, item, field.type, context, recorder, scratch) { by ->
                    failed.add(index to by)
                    continue
                }
            values.add(value)
        }
        return Outcome.Filled(Value.List(values), failed)
    }

    /** The value of `text`, or what [absent] does with what gave none. */
    private inline fun convertText(
        ops: List<CompiledOp>,
        text: String,
        type: Type,
        context: Context,
        recorder: Recorder,
        scratch: MapScratch?,
        absent: (String) -> Nothing,
    ): Value {
        val last = ops.lastOrNull()
        val value =
            if (last is CompiledOp.Timestamp && type == Type.TIMESTAMP) {
                val leading = applyOps(ops.subList(0, ops.size - 1), text, context, recorder, scratch) { absent(it.name) }
                val time = last.reader.readRfc3339(leading, context.reference)
                recorder.step(last, time?.rfc3339())
                (time ?: absent(last.name)).toTimestamp()?.let(Value::Timestamp)
            } else {
                coerce(applyOps(ops, text, context, recorder, scratch) { absent(it.name) }, type)
            }
        recorder.coerced(value)
        return value ?: absent(BY_TYPE)
    }
}

/** The text after `ops`, or what [absent] does with the op that gives none. */
internal inline fun applyOps(
    ops: List<CompiledOp>,
    text: String,
    context: Context,
    recorder: Recorder,
    scratch: MapScratch?,
    absent: (CompiledOp) -> Nothing,
): String {
    var current = text
    for (op in ops) {
        val output = op.apply(current, context, scratch)
        recorder.step(op, output)
        current = output ?: absent(op)
    }
    return current
}
