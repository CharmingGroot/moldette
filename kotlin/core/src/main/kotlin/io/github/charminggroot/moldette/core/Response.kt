package io.github.charminggroot.moldette.core

/** The outcome for one record. Failures are values, not errors (#3). */
public sealed interface Response {
    public data class Ok(public val mapped: Mapped) : Response

    public data class Malformed(public val malformed: io.github.charminggroot.moldette.core.Malformed) : Response

    /**
     * Required fields without a value, and every field the mapper emptied. A
     * field in both held text that was rejected (#250).
     */
    public data class MissingRequired(
        public val fields: List<String>,
        public val emptied: List<EmptiedField>,
    ) : Response

    /** Fields emptied by the mapper while strict mode is on (#5). */
    public data class Emptied(public val fields: List<EmptiedField>) : Response
}

/**
 * The number of responses per status. The resp layer never returns
 * [Response.Malformed]; parser results are counted with the same type.
 */
public data class StatusCounts(
    public val ok: Long = 0,
    public val malformed: Long = 0,
    public val missingRequired: Long = 0,
    public val emptied: Long = 0,
) {
    public companion object {
        @JvmStatic
        public fun of(responses: Iterable<Response>): StatusCounts {
            var ok = 0L
            var malformed = 0L
            var missingRequired = 0L
            var emptied = 0L
            for (response in responses) {
                when (response) {
                    is Response.Ok -> ok++
                    is Response.Malformed -> malformed++
                    is Response.MissingRequired -> missingRequired++
                    is Response.Emptied -> emptied++
                }
            }
            return StatusCounts(ok, malformed, missingRequired, emptied)
        }
    }
}

/** A raw record that does not match the format its parser expects. */
public data class Malformed(public val reason: String) {
    override fun toString(): String = reason
}
