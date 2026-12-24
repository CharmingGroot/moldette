package io.github.charminggroot.moldette.spec

import io.github.charminggroot.moldette.core.EmptiedField
import io.github.charminggroot.moldette.core.Explain
import io.github.charminggroot.moldette.core.ExplainClassifier
import io.github.charminggroot.moldette.core.ExplainCondition
import io.github.charminggroot.moldette.core.ExplainRead
import io.github.charminggroot.moldette.core.ExplainSource
import io.github.charminggroot.moldette.core.ExplainStep
import io.github.charminggroot.moldette.core.Response
import io.github.charminggroot.moldette.core.Value

// The JSON representation of responses, written as `moldette-spec` writes it
// with serde_json.
//
// A response is one object whose `status` is `ok`, `malformed`,
// `missing_required` or `emptied`:
//
// - `ok`: `fields`, the mapped fields in schema order, and `emptied`, the
//   names of the fields whose text gave no value.
// - `malformed`: `reason`.
// - `missing_required`: `fields`, the names of the required fields without a
//   value, and `emptied`, the names of every emptied field.
// - `emptied`: `fields`, the names of the fields.
//
// When there are emptied fields, `emptied_by` follows their names: an object
// of what gave no value for each, the name of an op, `type` for the
// conversion to the field type or `max_items` (#157).
//
// A response other than `ok` can name its record with `record`, a number.
//
// Values are JSON strings, numbers and booleans, and a list field is an array
// of them. A float that is not finite is a string (`"NaN"`, `"inf"`,
// `"-inf"`), an IP address is its text, and a timestamp is RFC 3339 text with
// its offset, or an object of `nanos`, `offset_seconds` and `seconds` when
// RFC 3339 cannot represent it.

/** A response in its JSON representation, with an optional `explain` entry. */
public class JsonResponse private constructor(
    private val response: Response,
    private val explain: Explain?,
    private val withExplain: Boolean,
    private val record: Long?,
) {
    public constructor(response: Response) : this(response, null, false, null)

    /**
     * Adds `record`, the number of the record in its input counting from 1,
     * to a response other than `ok` (#250).
     */
    public fun record(record: Long): JsonResponse = JsonResponse(response, explain, withExplain, record)

    public fun writeTo(out: Appendable) {
        out.append("{\"status\":")
        when (response) {
            is Response.Ok -> {
                out.append("\"ok\",\"fields\":{")
                response.mapped.values.forEachIndexed { index, (name, value) ->
                    if (index > 0) out.append(',')
                    writeString(out, name)
                    out.append(':')
                    writeValue(out, value)
                }
                out.append("},\"emptied\":")
                writeEmptied(out, response.mapped.emptied)
            }
            is Response.Malformed -> {
                out.append("\"malformed\",\"reason\":")
                writeString(out, response.malformed.reason)
            }
            is Response.MissingRequired -> {
                out.append("\"missing_required\",\"fields\":")
                writeStrings(out, response.fields)
                out.append(",\"emptied\":")
                writeEmptied(out, response.emptied)
            }
            is Response.Emptied -> {
                out.append("\"emptied\",\"fields\":")
                writeEmptied(out, response.fields)
            }
        }
        if (record != null && response !is Response.Ok) out.append(",\"record\":").append(record.toString())
        if (withExplain) {
            out.append(",\"explain\":")
            if (explain == null) out.append("null") else writeExplain(out, explain)
        }
        out.append('}')
    }

    public fun toJson(): String = StringBuilder().also(::writeTo).toString()

    public companion object {
        /** Adds an `explain` entry after the response, `null` when `explain` is `null`. */
        @JvmStatic
        public fun withExplain(response: Response, explain: Explain?): JsonResponse = JsonResponse(response, explain, true, null)
    }
}

/** A value in its JSON representation. */
public class JsonValue(
    private val value: Value,
) {
    public fun writeTo(out: Appendable) {
        writeValue(out, value)
    }

    public fun toJson(): String = StringBuilder().also(::writeTo).toString()
}

/**
 * How each field of a record was filled, in its JSON representation: an
 * object of `classifiers` (when there are any), `fields`, `schema` and
 * `version`.
 */
public class JsonExplain(
    private val explain: Explain,
) {
    public fun writeTo(out: Appendable) {
        writeExplain(out, explain)
    }

    public fun toJson(): String = StringBuilder().also(::writeTo).toString()
}

private fun writeValue(
    out: Appendable,
    value: Value,
) {
    when (value) {
        is Value.Str -> writeString(out, value.value)
        is Value.Int -> out.append(value.value.toString())
        is Value.Float -> {
            val number = value.value
            if (number.isFinite()) {
                out.append(formatFloat(number))
            } else {
                out.append(if (number.isNaN()) "\"NaN\"" else if (number > 0) "\"inf\"" else "\"-inf\"")
            }
        }
        is Value.Bool -> out.append(value.value.toString())
        is Value.Timestamp -> {
            val timestamp = value.value
            val text = rfc3339(timestamp)
            if (text != null) {
                out.append('"').append(text).append('"')
            } else {
                out.append("{\"nanos\":").append(timestamp.nanos.toString())
                out.append(",\"offset_seconds\":").append(timestamp.offsetSeconds.toString())
                out.append(",\"seconds\":").append(timestamp.seconds.toString()).append('}')
            }
        }
        is Value.Ip -> out.append('"').append(ipText(value.value)).append('"')
        is Value.List -> {
            out.append('[')
            value.items.forEachIndexed { index, item ->
                if (index > 0) out.append(',')
                writeValue(out, item)
            }
            out.append(']')
        }
    }
}

private fun writeExplain(
    out: Appendable,
    explain: Explain,
) {
    out.append('{')
    if (explain.classifiers.isNotEmpty()) {
        out.append("\"classifiers\":[")
        explain.classifiers.forEachIndexed { index, classifier ->
            if (index > 0) out.append(',')
            writeClassifier(out, classifier)
        }
        out.append("],")
    }
    out.append("\"fields\":[")
    explain.fields.forEachIndexed { index, field ->
        if (index > 0) out.append(',')
        out.append('{')
        writeConditions(out, field.conditions)
        out.append("\"name\":")
        writeString(out, field.name)
        out.append(',')
        writeReads(out, field.reads)
        out.append('}')
    }
    out.append("],\"schema\":")
    writeString(out, explain.schema)
    out.append(",\"version\":").append(explain.version.toString()).append('}')
}

private fun writeClassifier(
    out: Appendable,
    classifier: ExplainClassifier,
) {
    out.append('{')
    writeConditions(out, classifier.conditions)
    writeReads(out, classifier.reads)
    out.append(",\"rule\":").append(classifier.rule.toString())
    out.append(",\"values\":{")
    classifier.values.forEachIndexed { index, (field, text) ->
        if (index > 0) out.append(',')
        writeString(out, field)
        out.append(':')
        writeString(out, text)
    }
    out.append("}}")
}

/** Writes the member `conditions` before another member, unless there are none. */
private fun writeConditions(
    out: Appendable,
    conditions: List<ExplainCondition>,
) {
    if (conditions.isEmpty()) return
    out.append("\"conditions\":[")
    conditions.forEachIndexed { index, condition ->
        if (index > 0) out.append(',')
        out.append("{\"field\":")
        writeString(out, condition.field)
        out.append(",\"holds\":").append(condition.holds.toString())
        out.append(",\"rule\":").append(condition.rule.toString())
        if (condition.steps.isNotEmpty()) writeSteps(out, condition.steps)
        out.append(",\"text\":")
        writeOptionalString(out, condition.text)
        out.append('}')
    }
    out.append("],")
}

private fun writeReads(
    out: Appendable,
    reads: List<ExplainRead>,
) {
    out.append("\"reads\":[")
    reads.forEachIndexed { index, read ->
        if (index > 0) out.append(',')
        writeRead(out, read)
    }
    out.append(']')
}

private fun writeRead(
    out: Appendable,
    read: ExplainRead,
) {
    out.append('{')
    read.element?.let { out.append("\"element\":").append(it.toString()).append(',') }
    out.append("\"source\":")
    when (val source = read.source) {
        is ExplainSource.Field -> {
            out.append("{\"field\":")
            writeString(out, source.name)
            out.append('}')
        }
        ExplainSource.Constant -> out.append("\"constant\"")
        is ExplainSource.Template -> {
            out.append("{\"template\":")
            writeString(out, source.template)
            out.append('}')
        }
    }
    writeSteps(out, read.steps)
    out.append(",\"text\":")
    writeOptionalString(out, read.text)
    out.append(",\"value\":")
    val value = read.value
    if (value == null) out.append("null") else writeValue(out, value)
    out.append('}')
}

/** Writes the member `steps` after another member. */
private fun writeSteps(
    out: Appendable,
    steps: List<ExplainStep>,
) {
    out.append(",\"steps\":[")
    steps.forEachIndexed { index, step ->
        if (index > 0) out.append(',')
        out.append("{\"op\":")
        writeString(out, step.op)
        out.append(",\"output\":")
        writeOptionalString(out, step.output)
        out.append('}')
    }
    out.append(']')
}

/** Writes the names of `emptied`, then `emptied_by` unless there are none (#157). */
private fun writeEmptied(
    out: Appendable,
    emptied: List<EmptiedField>,
) {
    writeStrings(out, emptied.map { it.name })
    if (emptied.isEmpty()) return
    out.append(",\"emptied_by\":{")
    emptied.forEachIndexed { index, field ->
        if (index > 0) out.append(',')
        writeString(out, field.name)
        out.append(':')
        writeString(out, field.by)
    }
    out.append('}')
}

private fun writeStrings(
    out: Appendable,
    strings: List<String>,
) {
    out.append('[')
    strings.forEachIndexed { index, string ->
        if (index > 0) out.append(',')
        writeString(out, string)
    }
    out.append(']')
}

private fun writeOptionalString(
    out: Appendable,
    text: String?,
) {
    if (text == null) out.append("null") else writeString(out, text)
}

private const val HEX = "0123456789abcdef"

/**
 * Escapes as serde_json does. A lone surrogate, which a Rust string cannot
 * hold, is written as a `\u` escape.
 */
internal fun writeString(
    out: Appendable,
    text: String,
) {
    out.append('"')
    var start = 0
    for (i in text.indices) {
        val c = text[i]
        val escape =
            when {
                c == '"' -> "\\\""
                c == '\\' -> "\\\\"
                c == '\n' -> "\\n"
                c == '\r' -> "\\r"
                c == '\t' -> "\\t"
                c == '\b' -> "\\b"
                c == '\u000c' -> "\\f"
                c < ' ' -> unicodeEscape(c)
                Character.isHighSurrogate(c) && !(i + 1 < text.length && Character.isLowSurrogate(text[i + 1])) ->
                    unicodeEscape(c)
                Character.isLowSurrogate(c) && !(i > 0 && Character.isHighSurrogate(text[i - 1])) -> unicodeEscape(c)
                else -> continue
            }
        out.append(text, start, i).append(escape)
        start = i + 1
    }
    out.append(text, start, text.length).append('"')
}

private fun unicodeEscape(c: Char): String {
    val code = c.code
    return "\\u" + HEX[code shr 12 and 0xF] + HEX[code shr 8 and 0xF] + HEX[code shr 4 and 0xF] + HEX[code and 0xF]
}
