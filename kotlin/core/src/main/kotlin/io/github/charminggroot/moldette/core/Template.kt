package io.github.charminggroot.moldette.core

/** A piece of the `template` of a rule (#209). */
public sealed interface TemplatePiece {
    /** Text written as is, with `{{` and `}}` read as one brace. */
    public data class Text(
        public val text: String,
    ) : TemplatePiece

    /** The text of the parser field of this name, written `{name}`. */
    public data class Field(
        public val name: String,
    ) : TemplatePiece
}

/**
 * Splits `template` into text and field references, or `null` when a `{`
 * has no closing `}`, a name is empty or holds a `{`, or a `}` stands alone.
 */
public fun parseTemplate(template: String): List<TemplatePiece>? {
    val pieces = ArrayList<TemplatePiece>()
    val text = StringBuilder()
    val parsed =
        scanTemplate(template) { kind, part ->
            if (kind == PartKind.FIELD) {
                if (text.isNotEmpty()) {
                    pieces.add(TemplatePiece.Text(text.toString()))
                    text.setLength(0)
                }
                pieces.add(TemplatePiece.Field(part))
            } else {
                text.append(part)
            }
        }
    if (!parsed) return null
    if (text.isNotEmpty()) pieces.add(TemplatePiece.Text(text.toString()))
    return java.util.Collections.unmodifiableList(pieces)
}

/** The names of the fields `template` references, in order, or `null` when [parseTemplate] rejects it. */
public fun templateFields(template: String): List<String>? {
    val fields = ArrayList<String>()
    val parsed = scanTemplate(template) { kind, part -> if (kind == PartKind.FIELD) fields.add(part) }
    return if (parsed) java.util.Collections.unmodifiableList(fields) else null
}

private enum class PartKind { TEXT, FIELD }

private inline fun scanTemplate(
    template: String,
    visit: (PartKind, String) -> Unit,
): Boolean {
    var rest = 0
    while (true) {
        val at = template.indexOfAny(charArrayOf('{', '}'), rest)
        if (at < 0) break
        visit(PartKind.TEXT, template.substring(rest, at))
        val brace = template[at]
        if (at + 1 < template.length && template[at + 1] == brace) {
            visit(PartKind.TEXT, brace.toString())
            rest = at + 2
            continue
        }
        if (brace == '}') return false
        val end = template.indexOf('}', at + 1)
        if (end < 0) return false
        val name = template.substring(at + 1, end)
        if (name.isEmpty() || name.contains('{')) return false
        visit(PartKind.FIELD, name)
        rest = end + 1
    }
    visit(PartKind.TEXT, template.substring(rest))
    return true
}
