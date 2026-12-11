package io.github.charminggroot.moldette.mapper

import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertSame

/** The `case` tests of the Rust mapper. */
class CaseTest {
    @Test
    fun mapsFullCaseWithFinalSigmaAndWithoutLanguageRules() {
        val cases =
            listOf(
                Triple("Example.COM", "example.com", "EXAMPLE.COM"),
                Triple("straße", "straße", "STRASSE"),
                Triple("ẞ", "ß", "ẞ"),
                Triple("İstanbul", "i̇stanbul", "İSTANBUL"),
                Triple("ŉ", "ŉ", "ʼN"),
                Triple("ﬀ", "ﬀ", "FF"),
                Triple("ΟΔΟΣ", "οδος", "ΟΔΟΣ"),
                Triple("ΟΔΟΣ.", "οδος.", "ΟΔΟΣ."),
                Triple("ΟΔΟΣ'Α", "οδοσ'α", "ΟΔΟΣ'Α"),
                Triple("Σ", "σ", "Σ"),
                Triple(" Σ ", " σ ", " Σ "),
                Triple("AΣ'", "aς'", "AΣ'"),
                Triple("ǅ", "ǆ", "Ǆ"),
                Triple("ı i", "ı i", "I I"),
                Triple("日本語 123", "日本語 123", "日本語 123"),
                Triple("", "", ""),
            )
        for ((text, lower, upper) in cases) {
            assertEquals(lower, Case.lowercase(text), text)
            assertEquals(upper, Case.uppercase(text), text)
        }
    }

    @Test
    fun keepsATextWithoutMappingsBorrowed() {
        val lower = "abc 123"
        val upper = "ABC 123"
        assertSame(lower, Case.lowercase(lower))
        assertSame(upper, Case.uppercase(upper))
    }

    @Test
    fun mapsCharactersOutsideTheBasicPlane() {
        assertEquals("𐐨", Case.lowercase("𐐀"))
        assertEquals("𐐀", Case.uppercase("𐐨"))
    }
}
