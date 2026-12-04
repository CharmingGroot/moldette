package io.github.charminggroot.moldette.core

private const val MAX_VERSION: Long = 0xFFFF_FFFFL

/** Schema versions are unsigned 32-bit numbers, as in the Rust implementation. */
internal fun requireVersion(version: Long) {
    require(version in 0..MAX_VERSION) { "version $version is not between 0 and $MAX_VERSION" }
}
