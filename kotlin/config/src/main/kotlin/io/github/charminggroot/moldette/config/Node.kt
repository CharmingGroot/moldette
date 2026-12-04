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
