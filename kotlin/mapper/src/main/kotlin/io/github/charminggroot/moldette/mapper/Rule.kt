package io.github.charminggroot.moldette.mapper

import com.google.re2j.Matcher
import io.github.charminggroot.moldette.core.Context
import io.github.charminggroot.moldette.core.Field
import io.github.charminggroot.moldette.core.FieldRecord
import io.github.charminggroot.moldette.core.Mapped
import io.github.charminggroot.moldette.core.TemplatePiece
import io.github.charminggroot.moldette.core.Type
import io.github.charminggroot.moldette.core.Value
import io.github.charminggroot.moldette.core.parseTemplate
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
    internal val source: Source,
    internal val fallback: String?,
    internal val via: List<DeclaredOp>,
    internal val default: String?,
    internal val condition: Condition?,
) {
    internal sealed interface Source {
        data class Field(val name: String) : Source

        data class Coalesce(val names: List<String>) : Source

        data class Const(val value: String) : Source

        data class Template(val template: String) : Source
    }

    /** Reads the output field `target` from the source field `from`. */
    public constructor(target: String, from: String) : this(target, Source.Field(from), null, emptyList(), null, null)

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

    /** Removes leading and trailing whitespace. */
    public fun trim(): Rule = push(DeclaredOp.Trim)

    /** Splits the text on the code point `separator` and keeps the part at the zero-based `index`. */
    public fun split(
        separator: Int,
        index: Int,
    ): Rule = push(DeclaredOp.Split(separator, index))

    /** Splits the text on `separator` and keeps the part at the zero-based `index`. */
    public fun split(
        separator: Char,
        index: Int,
    ): Rule = split(separator.code, index)

    /**
     * Splits the text on the code point `separator` into the items of a list
     * field; the ops after it run on each item (#150). The build fails for a
     * field that is not a list and for a rule with a second `splitAll`.
     */
    public fun splitAll(separator: Int): Rule = push(DeclaredOp.SplitAll(separator))

    /** Like [splitAll] with a `Char` separator. */
    public fun splitAll(separator: Char): Rule = splitAll(separator.code)

    /**
     * Keeps the text matched by the capture group of `pattern`. The build
     * fails unless `pattern` is a valid regular expression with exactly one
     * capture group.
     */
    public fun extract(pattern: String): Rule = push(DeclaredOp.Extract(pattern))

    /**
     * Replaces each match of `pattern`, from the left and without overlap,
     * with `with`, where `${1}` or `${name}` is the text of a capture group
     * (empty when the group took no part in the match) and `$$` is `$`. A
     * text without a match is kept. The build fails on an invalid pattern, on
     * a pattern that can match the empty text, and on any other `$` in `with`
     * or a reference to a group the pattern does not have (#209).
     */
    public fun replace(
        pattern: String,
        with: String,
    ): Rule = push(DeclaredOp.Replace(pattern, with))

    /** Replaces the text with its value in `table`. The first entry wins when a key repeats. A text not in the table yields no value. */
    public fun lookup(table: List<Pair<String, String>>): Rule = lookupWith(table, Unmatched.Absent)

    /** Like [lookup], writing `unmatched` for a text not in the table. */
    public fun lookupWith(
        table: List<Pair<String, String>>,
        unmatched: Unmatched,
    ): Rule = push(DeclaredOp.Lookup(table.toList(), unmatched))

    /**
     * Replaces the text with the value of the first `(pattern, value)` rule
     * whose pattern matches anywhere in it. A text no pattern matches yields
     * no value. The build fails when `rules` is empty or a pattern is not
     * valid.
     */
    public fun classify(rules: List<Pair<String, String>>): Rule = push(DeclaredOp.Classify(rules.toList(), null))

    /** Like [classify], writing `default` for a text no pattern matches (#151). */
    public fun classifyWith(
        rules: List<Pair<String, String>>,
        default: String,
    ): Rule = push(DeclaredOp.Classify(rules.toList(), default))

    /**
     * Reads the text with the first of `formats` that matches it and writes it
     * as RFC 3339. Formats use the version 2 format description syntax of the
     * Rust `time` crate; a format without an offset reads the text as UTC, and
     * one without a time of day reads the start of the day. The build fails
     * when `formats` is empty or a format is not valid.
     */
    public fun timestamp(formats: List<String>): Rule = timestampWith(formats, TimestampDefaults())

    /** Like [timestamp], taking the year and the offset or time zone a format does not read from `defaults` (#95, #208). */
    public fun timestampWith(
        formats: List<String>,
        defaults: TimestampDefaults,
    ): Rule = push(DeclaredOp.Timestamp(formats.toList(), defaults))

    /** Treats an empty text as absent. */
    public fun emptyAsNone(): Rule = push(DeclaredOp.EmptyAsNone)

    /**
     * Writes the text in lowercase with the full case mappings of Unicode
     * 16.0.0, such as `ẞ` to `ß`, without language-specific mappings; a
     * capital sigma at the end of a word becomes `ς` (#209).
     */
    public fun lowercase(): Rule = push(DeclaredOp.Lowercase)

    /**
     * Writes the text in uppercase with the full case mappings of Unicode
     * 16.0.0, such as `ß` to `SS`, without language-specific mappings (#209).
     */
    public fun uppercase(): Rule = push(DeclaredOp.Uppercase)

    /** Applies a caller-defined op. Rules with custom ops are equal only when one is a copy of the other. */
    public fun via(op: Op): Rule = push(DeclaredOp.Custom(op))

    private fun push(op: DeclaredOp): Rule = copy(via = via + op)

    internal fun compile(
        field: Field,
        limits: BacktrackLimits,
        nextSlot: () -> Int,
    ): CompiledRule {
        val compiledCondition = condition?.compile(limits)
        if (source is Source.Coalesce && source.names.isEmpty()) throw invalidArgument("coalesce.from", "")
        val template =
            if (source is Source.Template) {
                parseTemplate(source.template) ?: throw invalidArgument("template", source.template)
            } else {
                emptyList()
            }
        if (default != null && (field.isList || coerce(default, field.type) == null)) {
            throw invalidArgument("default", default)
        }
        val listOps = via.indices.filter { via[it] is DeclaredOp.SplitAll }
        if (listOps.size > (if (field.isList) 1 else 0)) throw invalidArgument("split.index", "")
        return CompiledRule(this, compiledCondition, template, via.map { it.compile(limits, nextSlot) }, listOps.firstOrNull())
    }

    public companion object {
        /** Reads the first of the source fields `from` that is present in the record. The build fails when `from` is empty. */
        @JvmStatic
        public fun coalesce(
            target: String,
            from: List<String>,
        ): Rule = Rule(target, Source.Coalesce(from.toList()), null, emptyList(), null, null)

        /** Takes `value` without reading the record. */
        @JvmStatic
        public fun constant(
            target: String,
            value: String,
        ): Rule = Rule(target, Source.Const(value), null, emptyList(), null, null)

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
        ): Rule = Rule(target, Source.Template(template), null, emptyList(), null, null)
    }
}

internal class CompiledRule(
    private val declared: Rule,
    private val condition: CompiledCondition?,
    private val template: List<TemplatePiece>,
    private val via: List<CompiledOp>,
    private val listOp: Int?,
) {
    override fun equals(other: Any?): Boolean = other is CompiledRule && declared == other.declared

    override fun hashCode(): Int = declared.hashCode()

    private sealed interface Read {
        class Text(val text: String) : Read

        class Items(val items: List<String>) : Read
    }

    fun matchers(): List<Matcher> = via.filterIsInstance<CompiledOp.Extract>().map { it.matcher() }

    fun applies(
        record: FieldRecord,
        recorder: Recorder,
    ): Boolean = condition == null || condition.holds(record, recorder)

    fun run(
        field: Field,
        record: FieldRecord,
        context: Context,
        mapped: Mapped,
        recorder: Recorder,
        scratch: MapScratch?,
    ) {
        val list = field.isList
        val primary = read(record, list, recorder)
        var found = primary != null
        var value = primary?.let { convert(it, field, context, recorder, scratch) }
        if (value == null) {
            val fallback = declared.fallback?.let { readField(it, record, list, recorder) }
            found = found || fallback != null
            value = fallback?.let { convert(it, field, context, recorder, scratch) }
        }
        val default = declared.default
        if (!found && default != null) {
            recorder.constant(default)
            val converted = coerce(default, field.type)
            recorder.coerced(converted)
            value = converted?.let { it to emptyList() }
        }
        when {
            value != null -> {
                for (index in value.second) mapped.markEmptied("${field.name}[$index]")
                mapped.insert(field.name, value.first)
            }
            found -> mapped.markEmptied(field.name)
        }
    }

    private fun read(
        record: FieldRecord,
        list: Boolean,
        recorder: Recorder,
    ): Read? =
        when (val source = declared.source) {
            is Rule.Source.Field -> readField(source.name, record, list, recorder)
            is Rule.Source.Coalesce -> source.names.firstNotNullOfOrNull { readField(it, record, list, recorder) }
            is Rule.Source.Const -> {
                recorder.constant(source.value)
                Read.Text(source.value)
            }
            is Rule.Source.Template -> readTemplate(source.template, record, recorder)
        }

    private fun readTemplate(
        source: String,
        record: FieldRecord,
        recorder: Recorder,
    ): Read? {
        val text = StringBuilder()
        for (piece in template) {
            when (piece) {
                is TemplatePiece.Text -> text.append(piece.text)
                is TemplatePiece.Field -> {
                    val value = record.get(piece.name)
                    recorder.read(piece.name, value)
                    text.append(value ?: return null)
                }
            }
        }
        val written = text.toString()
        recorder.template(source, written)
        return Read.Text(written)
    }

    private fun readField(
        name: String,
        record: FieldRecord,
        list: Boolean,
        recorder: Recorder,
    ): Read? {
        if (list) {
            val items = record.getList(name)
            if (items != null) {
                recorder.items(name)
                return Read.Items(items)
            }
        }
        val text = record.get(name)
        recorder.read(name, text)
        return text?.let { Read.Text(it) }
    }

    private fun convert(
        read: Read,
        field: Field,
        context: Context,
        recorder: Recorder,
        scratch: MapScratch?,
    ): Pair<Value, List<Int>>? {
        val limit = field.itemLimit
        if (limit == null) {
            if (read !is Read.Text) return null
            return convertText(via, read.text, field.type, context, recorder, scratch)?.let { it to emptyList() }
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
                val text = applyOps(leading, read.text, context, recorder, scratch) ?: return null
                items = items(text, op)
            }
        }
        if (items.size > limit) return null
        val values = ArrayList<Value>(items.size)
        val failed = ArrayList<Int>()
        for ((index, item) in items.withIndex()) {
            recorder.element(index, item)
            val value = convertText(perItem, item, field.type, context, recorder, scratch)
            if (value != null) values.add(value) else failed.add(index)
        }
        return Value.List(values) to failed
    }

    private fun convertText(
        ops: List<CompiledOp>,
        text: String,
        type: Type,
        context: Context,
        recorder: Recorder,
        scratch: MapScratch?,
    ): Value? {
        val last = ops.lastOrNull()
        val value =
            if (last is CompiledOp.Timestamp && type == Type.TIMESTAMP) {
                val leading = applyOps(ops.subList(0, ops.size - 1), text, context, recorder, scratch) ?: return null
                val time = last.reader.readRfc3339(leading, context.reference)
                recorder.step(last, time?.rfc3339())
                (time ?: return null).toTimestamp()?.let(Value::Timestamp)
            } else {
                coerce(applyOps(ops, text, context, recorder, scratch) ?: return null, type)
            }
        recorder.coerced(value)
        return value
    }

    private fun applyOps(
        ops: List<CompiledOp>,
        text: String,
        context: Context,
        recorder: Recorder,
        scratch: MapScratch?,
    ): String? {
        var current = text
        for (op in ops) {
            val output = op.apply(current, context, scratch)
            recorder.step(op, output)
            current = output ?: return null
        }
        return current
    }
}
