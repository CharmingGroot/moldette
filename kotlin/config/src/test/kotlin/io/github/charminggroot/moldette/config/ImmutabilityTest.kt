package io.github.charminggroot.moldette.config

import java.lang.reflect.Modifier
import java.util.Collections
import java.util.IdentityHashMap
import kotlin.test.Test
import kotlin.test.assertEquals

class ImmutabilityTest {
    private val classified: String = """
schemas:
  - name: order
    version: 1
    fields:
      - {name: id, type: string, required: true}
      - {name: size, type: string}
      - {name: tags, type: string, list: true, max_items: 4}
parser:
  format: kv
  pair_delimiter: " "
  key_value_delimiter: "="
  fields: {id: id, alt: alt, n: n, tags: tags}
  none_values: ["-"]
mapper:
  schema: {name: order, version: 1}
  classifiers:
    - coalesce: [n, alt]
      via: [trim]
      fields: [kind, rank]
      rules:
        - {pattern: "^9", when: {field: id, exists: true}, values: {kind: x, rank: "1"}}
      default: {kind: y}
  rules:
    - {target: id, coalesce: [id, alt]}
    - target: size
      from: n
      when: {any: [{field: kind, equals: y}, {field: rank, exists: true}]}
      fallback: alt
      via:
        - classify: {rules: [{pattern: "^\\d{3,}$", value: large}], default: small}
    - target: tags
      candidates:
        - {from: tags, via: [{split: {separator: ","}}]}
        - {template: "{alt}"}
resp:
  schema: {name: order, version: 1}
"""

    private fun configurations(): List<Pair<String, String>> =
        listOf("nginx_access.yaml", "order_api.yaml", "order_bodies.yaml", "order_export.yaml").map { it to fixture(it) } +
            listOf("fixed orders" to FIXED_ORDERS, "classified" to classified)

    @Test
    fun configurationsSpecsReportsAndLineageExposeReadOnlyLists() {
        for ((name, text) in configurations()) {
            val config = Config.fromYaml(text)
            val specs = config.build(registry())
            assertEquals(emptyList(), mutableLists(config) + mutableLists(specs) + mutableLists(config.check()), name)
        }
    }

    @Test
    fun loadErrorsExposeReadOnlyKeys() {
        val error = yamlError("schemas: []\nmapper:\n  schema: {name: order, version: 1}\n  rules:\n    - {target: id}\n")
        assertEquals(emptyList(), mutableLists(error.kind))
    }

    private fun mutableLists(root: Any): List<String> {
        val found = ArrayList<String>()
        val seen = Collections.newSetFromMap(IdentityHashMap<Any, Boolean>())

        fun visit(
            value: Any?,
            path: String,
        ) {
            if (value == null || !seen.add(value)) return
            when {
                value is List<*> -> {
                    if (isMutable(value)) found.add(path)
                    value.forEachIndexed { i, item -> visit(item, "$path[$i]") }
                }
                value is Pair<*, *> -> {
                    visit(value.first, "$path.first")
                    visit(value.second, "$path.second")
                }
                value.javaClass.name.startsWith("io.github.charminggroot.moldette.") ->
                    value.javaClass.methods
                        .filter { it.parameterCount == 0 && it.name.startsWith("get") && '$' !in it.name && !Modifier.isStatic(it.modifiers) }
                        .filter { it.declaringClass.name.startsWith("io.github.charminggroot.moldette.") }
                        .forEach { visit(it.invoke(value), "$path.${it.name.removePrefix("get")}") }
            }
        }
        visit(root, root.javaClass.simpleName)
        return found
    }

    private fun isMutable(list: List<*>): Boolean {
        @Suppress("UNCHECKED_CAST")
        val target =
            try {
                list as MutableList<Any?>
            } catch (_: ClassCastException) {
                return false
            }
        return try {
            if (target.isEmpty()) {
                target.add(null)
                target.removeAt(0)
            } else {
                target[0] = target[0]
            }
            true
        } catch (_: UnsupportedOperationException) {
            false
        }
    }
}
