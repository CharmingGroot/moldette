package io.github.charminggroot.moldette.config

import io.github.charminggroot.moldette.mapper.Op
import io.github.charminggroot.moldette.parser.Format
import io.github.charminggroot.moldette.parser.Parser
import java.util.TreeMap

/**
 * Constructors of the caller-defined ops and formats a configuration names.
 * It is passed to [Config.build]; nothing is registered globally (#2).
 * Immutable: registering returns a new registry.
 */
public class Registry private constructor(
    private val ops: Map<String, (Arguments) -> Op>,
    private val formats: Map<String, (Arguments) -> Pair<String, Format>>,
) {
    public constructor() : this(emptyMap(), emptyMap())

    /**
     * Registers the constructor of the op named `name` in `via`. Fails when
     * `name` is a built-in op or is already registered; the build fails when
     * [Op.name] of the constructed op is not `name`.
     *
     * @throws RegistryException
     */
    public fun op(
        name: String,
        constructor: (Arguments) -> Op,
    ): Registry = Registry(insert(ops, BUILT_IN_OPS, name, constructor), formats)

    /**
     * Registers the constructor of the parser named `name` in `format`.
     * Fails when `name` is a built-in format or is already registered; the
     * build fails when [Parser.name] of the constructed parser is not `name`.
     *
     * @throws RegistryException
     */
    public fun <P : Any> format(
        name: String,
        constructor: (Arguments) -> Parser<P>,
    ): Registry {
        val format = { arguments: Arguments ->
            val parser = constructor(arguments)
            parser.name to Format.custom(parser)
        }
        return Registry(ops, insert(formats, BUILT_IN_FORMATS, name, format))
    }

    internal fun buildOp(
        name: String,
        arguments: Arguments,
    ): Op {
        val op = construct(ops[name], arguments, LoadErrorKind.UnknownOp(name))
        if (op.name != name) throw arguments.error(LoadErrorKind.NameMismatch(name, op.name))
        return op
    }

    internal fun buildFormat(
        name: String,
        arguments: Arguments,
    ): Format {
        val (reported, format) = construct(formats[name], arguments, LoadErrorKind.UnknownFormat(name))
        if (reported != name) throw arguments.keyError("format", LoadErrorKind.NameMismatch(name, reported))
        return format
    }

    override fun toString(): String = "Registry(ops=${ops.keys}, formats=${formats.keys})"
}

private fun <C> insert(
    table: Map<String, C>,
    builtIn: List<Pair<String, List<String>>>,
    name: String,
    constructor: C,
): Map<String, C> {
    if (builtInKeys(builtIn, name) != null) throw RegistryException.BuiltInName(name)
    if (name in table) throw RegistryException.DuplicateName(name)
    return TreeMap(table).apply { put(name, constructor) }
}

private fun <T> construct(
    constructor: ((Arguments) -> T)?,
    arguments: Arguments,
    unknown: LoadErrorKind,
): T {
    if (constructor == null) throw arguments.error(unknown)
    val fresh = arguments.unread()
    val value = constructor(fresh)
    fresh.rejectUnread()
    return value
}

/** A name that cannot be registered in a [Registry]. */
public sealed class RegistryException(
    message: String,
) : IllegalArgumentException(message) {
    /**
     * The name of a built-in op or format, which a configuration always
     * resolves to the built-in one.
     */
    public class BuiltInName(
        public val name: String,
    ) : RegistryException("`$name` is a built-in name")

    public class DuplicateName(
        public val name: String,
    ) : RegistryException("`$name` is registered more than once")
}
