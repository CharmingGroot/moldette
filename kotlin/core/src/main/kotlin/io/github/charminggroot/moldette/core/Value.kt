package io.github.charminggroot.moldette.core

import java.net.InetAddress

/** A value converted to an output schema type. */
public sealed interface Value {
    public data class Str(public val value: String) : Value

    public data class Int(public val value: Long) : Value

    public data class Float(public val value: Double) : Value

    public data class Bool(public val value: Boolean) : Value

    public data class Timestamp(public val value: io.github.charminggroot.moldette.core.Timestamp) : Value

    public data class Ip(public val value: InetAddress) : Value

    /** The items of a list field, each of the field's type (#150). */
    public data class List(public val items: kotlin.collections.List<Value>) : Value
}
