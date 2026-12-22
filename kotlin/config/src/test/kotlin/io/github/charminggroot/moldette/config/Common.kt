package io.github.charminggroot.moldette.config

import io.github.charminggroot.moldette.core.Malformed
import io.github.charminggroot.moldette.core.PatternErrorKind
import io.github.charminggroot.moldette.core.SpecException
import io.github.charminggroot.moldette.core.Value
import io.github.charminggroot.moldette.mapper.Op
import io.github.charminggroot.moldette.parser.Parser
import java.io.File
import kotlin.test.assertFailsWith
import kotlin.test.assertNotNull

const val ORDER_SCHEMA: String = """
schemas:
  - name: order
    version: 1
    fields:
      - {name: id, type: string}
      - {name: amount, type: float}
      - {name: placed_at, type: timestamp}
"""

const val NO_RULES: String = """schemas:
  - name: order
    version: 1
    fields:
      - {name: id, type: string, required: true}
      - {name: note, type: string}
      - {name: amount, type: float}
parser:
  format: kv
  pair_delimiter: " "
  key_value_delimiter: "="
  fields: {amount: amount}
mapper:
  schema: {name: order, version: 1}
"""

const val DEPRECATED_FIELDS: String = """schemas:
  - name: order
    version: 1
    fields:
      - {name: id, type: string, required: true}
      - {name: coupon, type: string, required: true, deprecated: true}
      - {name: note, type: string, deprecated: true}
      - {name: channel, type: string, deprecated: true}
      - {name: amount, type: float}
parser:
  format: kv
  pair_delimiter: " "
  key_value_delimiter: "="
  fields: {id: id, note: note, total: total}
mapper:
  schema: {name: order, version: 1}
  rules:
    - {target: amount, from: total}
    - {target: channel, constant: web}
resp:
  schema: {name: order, version: 1}
"""

const val FIXED_ORDERS: String = """
schemas:
  - name: order
    version: 1
    fields:
      - {name: order_id, type: string, required: true}
      - {name: status, type: string}
      - {name: amount, type: float}
parser:
  format: fixed_width
  padding: "."
  widths: [6, 8, 8]
  fields: {order_id: "0", status: "1", amount: "2"}
mapper:
  schema: {name: order, version: 1}
  rules:
    - target: order_id
      from: order_id
      via:
        - pad: {width: 8, fill: "0"}
    - target: status
      from: status
      via:
        - relabel: {pairs: {paid: settled, open: pending}}
        - upper
resp:
  schema: {name: order, version: 1}
"""

/** A file of the repository, read from the module directory Gradle runs the tests in. */
fun repositoryFile(path: String): String = File("../../$path").readText()

fun fixture(name: String): String = repositoryFile("rust/crates/moldette-config/tests/fixtures/$name")

fun buildYaml(
    text: String,
    registry: Registry,
): Specs = Config.fromYaml(text).build(registry)

fun buildError(
    text: String,
    registry: Registry,
): LoadException = assertFailsWith<LoadException> { buildYaml(text, registry) }

fun yamlError(text: String): LoadException = assertFailsWith<LoadException> { Config.fromYaml(text) }

fun jsonError(text: String): LoadException = assertFailsWith<LoadException> { Config.fromJson(text) }

/** The kind, the key path and the line and column of an error. */
fun location(err: LoadException): Triple<LoadErrorKind, String, Pair<Int, Int>?> =
    Triple(err.kind, err.path, err.position?.let { it.line to it.column })

/** The kind and the key path of an error that has a position. */
fun placed(err: LoadException): Pair<LoadErrorKind, String> {
    assertNotNull(err.position, err.message)
    return err.kind to err.path
}

fun spec(error: SpecException): LoadErrorKind = LoadErrorKind.Spec(error)

fun invalidArgument(
    name: String,
    value: String,
): SpecException = SpecException.InvalidArgument(name, value)

fun invalidPattern(
    name: String,
    pattern: String,
): SpecException = SpecException.InvalidPattern(name, pattern, PatternErrorKind.SYNTAX)

fun text(value: String): Value = Value.Str(value)

class Pad(
    private val width: Int,
    private val fill: Int,
) : Op {
    override val name: String get() = "pad"

    override fun apply(text: String): String {
        val missing = width - text.codePointCount(0, text.length)
        if (missing <= 0) return text
        return buildString {
            repeat(missing) { appendCodePoint(fill) }
            append(text)
        }
    }
}

fun pad(arguments: Arguments): Op {
    val width = arguments.integer("width")
    if (width == 0) throw arguments.specError("width", invalidArgument("pad.width", "0"))
    val fill = if (arguments.containsKey("fill")) arguments.character("fill") else ' '.code
    return Pad(width, fill)
}

object Upper : Op {
    override val name: String get() = "upper"

    override fun apply(text: String): String = text.uppercase()
}

class Relabel(
    private val pairs: List<Pair<String, String>>,
) : Op {
    override val name: String get() = "relabel"

    override fun apply(text: String): String = pairs.find { it.first == text }?.second ?: text
}

fun relabel(arguments: Arguments): Op = Relabel(arguments.map("pairs").map { (from, to) -> from to to.string() })

class FixedWidth(
    private val columns: List<IntRange>,
    private val padding: Int,
) : Parser<IntRange> {
    override val name: String get() = "fixed_width"

    override fun path(path: String): IntRange? = path.toIntOrNull()?.let(columns::getOrNull)

    override fun read(
        raw: String,
        paths: List<IntRange>,
        values: Array<String?>,
    ): Malformed? {
        paths.forEachIndexed { i, path ->
            if (path.last >= raw.length) return Malformed("record is shorter than its columns")
            values[i] = raw.substring(path).trimEnd { it.code == padding }
        }
        return null
    }
}

fun fixedWidth(arguments: Arguments): FixedWidth {
    val padding = if (arguments.containsKey("padding")) arguments.character("padding") else ' '.code
    val columns = ArrayList<IntRange>()
    var start = 0
    for (width in arguments.list("widths")) {
        val size = width.integer()
        if (size == 0) throw width.specError(invalidArgument("fixed_width.widths", "0"))
        columns.add(start until start + size)
        start += size
    }
    return FixedWidth(columns, padding)
}

fun registry(): Registry =
    Registry()
        .op("pad", ::pad)
        .op("relabel", ::relabel)
        .op("upper") { Upper }
        .format("fixed_width", ::fixedWidth)
