package io.github.charminggroot.moldette.core

/** What a caller knows about the records it hands over, beyond their text. */
public data class Context(
    public val reference: Timestamp? = null,
) {
    public companion object {
        /**
         * A context whose reference time, such as when the records were
         * received, gives the year of a timestamp whose format reads none
         * (#149).
         */
        @JvmStatic
        public fun withReference(reference: Timestamp): Context = Context(reference)
    }
}
