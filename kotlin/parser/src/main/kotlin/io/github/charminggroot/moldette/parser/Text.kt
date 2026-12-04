package io.github.charminggroot.moldette.parser

import java.math.BigInteger

private val MAX_USIZE: BigInteger = BigInteger.ONE.shiftLeft(64) - BigInteger.ONE

internal fun withoutLineBreak(raw: String): String =
    when {
        raw.endsWith("\r\n") -> raw.substring(0, raw.length - 2)
        raw.endsWith("\n") -> raw.substring(0, raw.length - 1)
        else -> raw
    }

/** A zero-based index without leading zeros, as Rust `usize` reads it, or `null`. */
internal fun arrayIndex(token: String): BigInteger? {
    if (token.isEmpty() || (token.length > 1 && token[0] == '0') || !token.all { it in '0'..'9' }) return null
    return token.toBigInteger().takeIf { it <= MAX_USIZE }
}

internal fun codePointText(c: Int): String = String(Character.toChars(c))

/** Splits at the first of `delimiters`; returns the text before it, the delimiter and the text after it. */
internal fun splitAtFirst(
    text: String,
    vararg delimiters: Int,
): Triple<String, Int, String>? {
    var i = 0
    while (i < text.length) {
        val c = text.codePointAt(i)
        if (c in delimiters) return Triple(text.substring(0, i), c, text.substring(i + Character.charCount(c)))
        i += Character.charCount(c)
    }
    return null
}
