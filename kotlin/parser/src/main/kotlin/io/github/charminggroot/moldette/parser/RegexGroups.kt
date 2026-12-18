package io.github.charminggroot.moldette.parser

import com.google.re2j.Matcher
import io.github.charminggroot.moldette.core.SpecException
import io.github.charminggroot.moldette.regex.BacktrackLimits
import io.github.charminggroot.moldette.regex.BacktrackMatcher
import io.github.charminggroot.moldette.regex.BacktrackRegex
import io.github.charminggroot.moldette.regex.RegexSyntaxException
import io.github.charminggroot.moldette.regex.RustRegex

internal class RegexGroups(
    pattern: String,
    names: List<String>,
    private val limits: BacktrackLimits,
) {
    private val backtracking: BacktrackRegex?
    private val linear: RustRegex?

    init {
        try {
            backtracking = limits.compile(pattern)
            linear = if (backtracking == null) RustRegex.compile(pattern) else null
        } catch (e: RegexSyntaxException) {
            throw SpecException.InvalidPattern("pattern", pattern, e.kind)
        }
    }

    private val groups: List<Int> =
        (backtracking?.captureNames ?: linear?.captureNames.orEmpty()).let { known ->
            names.map { name -> known.indexOf(name).takeIf { it >= 0 } ?: throw SpecException.InvalidPath(name) }
        }

    fun matcher(): Matcher? = if (linear?.onePass == null) linear?.compiled?.matcher("") else null

    fun slots(): IntArray? = linear?.onePass?.let { IntArray(it.slotCount) }

    fun find(
        raw: String,
        values: Array<String?>,
        matcher: Matcher?,
        slots: IntArray?,
    ) {
        val text = withoutLineBreak(raw)
        if (backtracking != null) {
            val search = backtracking.matcher(text, limits.steps)
            when (search.find(0)) {
                BacktrackMatcher.Result.MATCH -> {}
                BacktrackMatcher.Result.NO_MATCH -> noMatch()
                BacktrackMatcher.Result.OUT_OF_STEPS -> malformed("the pattern reached the limit of `backtrack_steps`")
            }
            for ((i, group) in groups.withIndex()) values[i] = search.group(group)
            return
        }
        val onePass = linear!!.onePass
        if (onePass != null) {
            val found = slots ?: IntArray(onePass.slotCount)
            if (!onePass.match(text, found)) noMatch()
            for ((i, group) in groups.withIndex()) {
                val start = found[group * 2]
                values[i] = if (start < 0) null else text.substring(start, found[group * 2 + 1])
            }
            return
        }
        val matched = matcher?.reset(text) ?: linear.compiled.matcher(text)
        if (!matched.find()) noMatch()
        for ((i, group) in groups.withIndex()) values[i] = matched.group(group)
    }

    private fun noMatch(): Nothing = malformed("record does not match the pattern")
}
