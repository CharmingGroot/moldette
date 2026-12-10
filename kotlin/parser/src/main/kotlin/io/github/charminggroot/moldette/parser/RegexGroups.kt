package io.github.charminggroot.moldette.parser

import io.github.charminggroot.moldette.core.SpecException
import io.github.charminggroot.moldette.regex.RegexSyntaxException
import io.github.charminggroot.moldette.regex.RustRegex

internal class RegexGroups(
    pattern: String,
    names: List<String>,
) {
    private val regex: RustRegex =
        try {
            RustRegex.compile(pattern)
        } catch (e: RegexSyntaxException) {
            throw SpecException.InvalidPattern("pattern", pattern, e.kind)
        }
    private val groups: List<Int> =
        names.map { name -> regex.captureNames.indexOf(name).takeIf { it >= 0 } ?: throw SpecException.InvalidPath(name) }

    fun find(
        raw: String,
        values: Array<String?>,
    ) {
        val matcher = regex.compiled.matcher(withoutLineBreak(raw))
        if (!matcher.find()) malformed("record does not match the pattern")
        for ((i, group) in groups.withIndex()) values[i] = matcher.group(group)
    }
}
