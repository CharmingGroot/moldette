package io.github.charminggroot.moldette.core

import kotlin.test.Test
import kotlin.test.assertEquals

class SpecExceptionTest {
    @Test
    fun invalidArgumentNamesTheArgumentAndValue() {
        val err = SpecException.InvalidArgument("delimiter", "\"")
        assertEquals("argument `delimiter` has invalid value `\"`", err.message)
    }

    @Test
    fun invalidPatternNamesTheArgumentPatternAndKind() {
        val err = SpecException.InvalidPattern("extract.pattern", "a++", PatternErrorKind.NESTED_REPETITION)
        assertEquals(
            "argument `extract.pattern` has pattern `a++`: a repetition of a repetition needs a group",
            err.message,
        )
    }
}
