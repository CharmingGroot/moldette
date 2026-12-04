package io.github.charminggroot.moldette.core

import kotlin.test.Test
import kotlin.test.assertEquals

class SpecExceptionTest {
    @Test
    fun invalidArgumentNamesTheArgumentAndValue() {
        val err = SpecException.InvalidArgument("delimiter", "\"")
        assertEquals("argument `delimiter` has invalid value `\"`", err.message)
    }
}
