package io.github.charminggroot.moldette.config

/** A one-based line and column in the configuration text. */
@ConsistentCopyVisibility
public data class Position internal constructor(
    public val line: Int,
    public val column: Int,
)

internal fun located(
    path: String,
    message: String,
    position: Position?,
): String =
    buildString {
        if (path.isNotEmpty()) append(path).append(": ")
        append(message)
        if (position != null) append(" at line ${position.line}, column ${position.column}")
    }
