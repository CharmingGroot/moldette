package io.github.charminggroot.moldette.parser

import io.github.charminggroot.moldette.core.SpecException
import java.math.BigInteger

private const val QUOTE = '"'.code

internal class DelimitedColumns(
    delimiter: Int,
    columns: List<String>,
) {
    private val delimiter = codePointText(delimiter)

    /** Target columns and their fields, by column. */
    private val targets: List<Pair<BigInteger, Int>>

    init {
        if (delimiter == QUOTE || delimiter == '\n'.code || delimiter == '\r'.code) {
            throw SpecException.InvalidArgument("delimiter", codePointText(delimiter))
        }
        targets =
            columns
                .mapIndexed { field, column -> (arrayIndex(column) ?: throw SpecException.InvalidPath(column)) to field }
                .sortedBy { it.first }
    }

    fun find(
        raw: String,
        values: Array<String?>,
    ) {
        var next = 0
        var rest: String? = withoutLineBreak(raw)
        var column = BigInteger.ZERO
        while (rest != null) {
            val (value, after) = splitColumn(rest)
            while (next < targets.size && targets[next].first == column) {
                values[targets[next].second] = value
                next++
            }
            rest = after
            column += BigInteger.ONE
        }
    }

    private fun splitColumn(text: String): Pair<String, String?> {
        if (text.startsWith('"')) {
            val (value, after) = unquote(text.substring(1))
            if (after.isEmpty()) return value to null
            if (!after.startsWith(delimiter)) malformed("text follows a closing quote")
            return value to after.substring(delimiter.length)
        }
        val at = text.indexOf(delimiter)
        return if (at < 0) text to null else text.substring(0, at) to text.substring(at + delimiter.length)
    }

    private fun unquote(quoted: String): Pair<String, String> {
        val buffer = StringBuilder()
        var rest = quoted
        while (true) {
            val at = rest.indexOf('"')
            if (at < 0) malformed("quoted field is not closed")
            val text = rest.substring(0, at)
            val after = rest.substring(at + 1)
            if (after.startsWith('"')) {
                buffer.append(text).append('"')
                rest = after.substring(1)
            } else {
                return buffer.append(text).toString() to after
            }
        }
    }
}
