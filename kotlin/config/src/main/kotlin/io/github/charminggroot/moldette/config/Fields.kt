package io.github.charminggroot.moldette.config

internal data class Declared(
    val name: String,
    val path: String,
    val position: Position?,
)

internal fun parserFieldNames(
    section: ParserSection,
    path: String,
): List<Declared> {
    val fieldsPath = keyPath(path, "fields")
    val names =
        section.fields.mapIndexedTo(ArrayList()) { i, (name, _) ->
            Declared(name, keyPath(fieldsPath, name), section.fieldPositions.getOrNull(i))
        }
    section.bodies.forEachIndexed { i, body -> names.addAll(parserFieldNames(body.parser, bodyPath(path, i))) }
    return names
}

internal fun bodyPath(
    path: String,
    index: Int,
): String = indexPath(keyPath(path, "bodies"), index)

internal fun listFieldNames(section: ParserSection): List<String> {
    val names =
        if (section.format == FormatEntry.Json) {
            section.fields.filter { (_, path) -> path.split('/').drop(1).any { it == "-" } }.mapTo(ArrayList()) { it.first }
        } else {
            ArrayList()
        }
    for (body in section.bodies) names.addAll(listFieldNames(body.parser))
    return names
}

/** The tests of a condition at `path`, each with its own path. */
internal fun conditionTests(
    entry: ConditionEntry,
    path: String,
): List<Pair<String, ConditionEntry.Test>> {
    fun list(
        key: String,
        conditions: List<ConditionEntry>,
    ) = conditions.withIndex().flatMap { (i, condition) -> conditionTests(condition, indexPath(keyPath(path, key), i)) }
    return when (entry) {
        is ConditionEntry.Test -> listOf(path to entry)
        is ConditionEntry.All -> list("all", entry.conditions)
        is ConditionEntry.Any -> list("any", entry.conditions)
    }
}
