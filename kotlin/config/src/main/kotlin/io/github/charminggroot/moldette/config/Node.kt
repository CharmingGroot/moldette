package io.github.charminggroot.moldette.config

internal class Node(
    val value: NodeValue,
    val position: Position?,
) {
    override fun equals(other: Any?): Boolean = other is Node && value == other.value

    override fun hashCode(): Int = value.hashCode()
}

internal sealed interface NodeValue {
    data class Map(
        val entries: List<Entry>,
    ) : NodeValue

    data class Sequence(
        val items: List<Node>,
    ) : NodeValue

    data class Plain(
        val text: String,
    ) : NodeValue

    data class Text(
        val text: String,
    ) : NodeValue

    data class Number(
        val text: String,
    ) : NodeValue

    data class Bool(
        val value: Boolean,
    ) : NodeValue

    data object Null : NodeValue
}

internal class Key(
    val text: String,
    val position: Position?,
) {
    override fun equals(other: Any?): Boolean = other is Key && text == other.text

    override fun hashCode(): Int = text.hashCode()
}

internal data class Entry(
    val key: Key,
    val node: Node,
)

/** The nodes a [Config] was read from, kept to place the errors of its build. Not part of its value, so two are always equal (#314). */
internal class Source(
    val root: Node,
) {
    override fun equals(other: Any?): Boolean = other is Source

    override fun hashCode(): Int = 0

    override fun toString(): String = "Source"
}

/** The position of the node whose key path, as [keyPath] and [indexPath] write it, is `path`. */
internal fun positionAt(
    root: Node,
    path: String,
): Position? = find(root, "", path)?.position

private fun find(
    node: Node,
    at: String,
    path: String,
): Node? {
    if (at == path) return node
    if (!path.startsWith(at)) return null
    return when (val value = node.value) {
        is NodeValue.Map -> value.entries.firstNotNullOfOrNull { (key, child) -> find(child, keyPath(at, key.text), path) }
        is NodeValue.Sequence ->
            value.items.withIndex().firstNotNullOfOrNull { (i, item) -> find(item, indexPath(at, i), path) }
        else -> null
    }
}

internal const val MAX_DEPTH = 128

internal fun keyPath(
    path: String,
    key: String,
): String = if (path.isEmpty()) key else "$path.$key"

internal fun indexPath(
    path: String,
    index: Int,
): String = "$path[$index]"

internal fun rejectDuplicateKeys(
    node: Node,
    path: String,
) {
    when (val value = node.value) {
        is NodeValue.Map -> {
            val seen = HashSet<String>()
            for ((key, child) in value.entries) {
                if (!seen.add(key.text)) {
                    throw LoadException(LoadErrorKind.DuplicateKey(key.text), path, key.position)
                }
                rejectDuplicateKeys(child, keyPath(path, key.text))
            }
        }
        is NodeValue.Sequence -> value.items.forEachIndexed { i, item -> rejectDuplicateKeys(item, indexPath(path, i)) }
        else -> {}
    }
}
