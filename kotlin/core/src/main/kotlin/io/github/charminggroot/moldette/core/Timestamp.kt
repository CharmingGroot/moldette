package io.github.charminggroot.moldette.core

/** A point in time with the UTC offset it was written in. */
@ConsistentCopyVisibility
public data class Timestamp private constructor(
    /** Seconds since the Unix epoch, in UTC. */
    public val seconds: Long,
    public val nanos: Int,
    public val offsetSeconds: Int,
) {
    public companion object {
        private const val MAX_OFFSET_SECONDS: Int = 24 * 60 * 60 - 1

        /**
         * Returns `null` when `nanos` is negative or not below one second, or
         * the offset is a day or more.
         */
        @JvmStatic
        public fun of(seconds: Long, nanos: Int, offsetSeconds: Int): Timestamp? =
            if (nanos in 0..<1_000_000_000 && offsetSeconds in -MAX_OFFSET_SECONDS..MAX_OFFSET_SECONDS) {
                Timestamp(seconds, nanos, offsetSeconds)
            } else {
                null
            }
    }
}
