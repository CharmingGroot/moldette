package io.github.charminggroot.moldette.mapper

import io.github.charminggroot.moldette.core.FieldRecord
import io.github.charminggroot.moldette.core.TemplatePiece
import io.github.charminggroot.moldette.core.parseTemplate

/** Where a rule or a classifier takes its text from. */
internal sealed interface Source {
    data class Field(val name: String) : Source

    data class Coalesce(val names: List<String>) : Source

    data class Const(val value: String) : Source

    data class Template(val template: String) : Source

    /** The pieces of a template; empty for another source. */
    fun compile(): List<TemplatePiece> =
        when (this) {
            is Coalesce -> if (names.isEmpty()) throw invalidArgument("coalesce.from", "") else emptyList()
            is Template -> parseTemplate(template) ?: throw invalidArgument("template", template)
            else -> emptyList()
        }

    /** Reads the text, or the list when [list] is set. [pieces] are those [compile] gives. */
    fun read(
        pieces: List<TemplatePiece>,
        fields: Fields,
        list: Boolean,
        recorder: Recorder,
    ): Read? =
        when (this) {
            is Field -> readField(name, fields, list, recorder)
            is Coalesce -> names.firstNotNullOfOrNull { readField(it, fields, list, recorder) }
            is Const -> {
                recorder.constant(value)
                Read.Text(value)
            }
            is Template -> readTemplate(template, pieces, fields, recorder)
        }
}

/** The fields a rule reads: those the classifiers give, and those of the record (#320). */
internal class Fields(
    private val record: FieldRecord,
    private val classified: FieldRecord?,
) {
    fun text(name: String): String? = classified?.get(name) ?: record.get(name)

    fun list(name: String): List<String>? = record.getList(name)
}

internal sealed interface Read {
    class Text(val text: String) : Read

    class Items(val items: List<String>) : Read
}

private fun readTemplate(
    template: String,
    pieces: List<TemplatePiece>,
    fields: Fields,
    recorder: Recorder,
): Read? {
    val text = StringBuilder()
    for (piece in pieces) {
        when (piece) {
            is TemplatePiece.Text -> text.append(piece.text)
            is TemplatePiece.Field -> {
                val value = fields.text(piece.name)
                recorder.read(piece.name, value)
                text.append(value ?: return null)
            }
        }
    }
    val written = text.toString()
    recorder.template(template, written)
    return Read.Text(written)
}

internal fun readField(
    name: String,
    fields: Fields,
    list: Boolean,
    recorder: Recorder,
): Read? {
    if (list) {
        val items = fields.list(name)
        if (items != null) {
            recorder.items(name)
            return Read.Items(items)
        }
    }
    val text = fields.text(name)
    recorder.read(name, text)
    return text?.let { Read.Text(it) }
}
