package io.github.charminggroot.moldette.bench

import io.github.charminggroot.moldette.Pipeline
import io.github.charminggroot.moldette.config.Config
import io.github.charminggroot.moldette.config.Registry
import io.github.charminggroot.moldette.core.Field
import io.github.charminggroot.moldette.core.OutputSchema
import io.github.charminggroot.moldette.core.Type
import io.github.charminggroot.moldette.mapper.MapperSpec
import io.github.charminggroot.moldette.mapper.Rule
import io.github.charminggroot.moldette.parser.Format
import io.github.charminggroot.moldette.parser.ParserSpec
import io.github.charminggroot.moldette.resp.RespSpec

// The specs and configurations of the Rust benchmark crates, built the same
// way: layer specs with the layer builders only, and the pipeline from the
// workload configuration.

private const val ACCESS_LOG_PATTERN =
    """^(?P<remote_addr>\S+) \S+ \S+ \[(?P<time_local>[^\]]+)\] "(?P<method>\S+) (?P<uri>\S+) (?P<protocol>[^"]+)" """ +
        """(?P<status>\d{3}) (?P<bytes>\d+|-) "(?P<referer>[^"]*)" "(?P<agent>[^"]*)" "(?P<forwarded_for>[^"]*)"${'$'}"""

public fun parserSpec(workload: Workload): ParserSpec {
    val (format, fields, emptyAsNone) =
        when (workload) {
            Workload.ACCESS_LOG ->
                Triple(
                    Format.Regex(ACCESS_LOG_PATTERN),
                    listOf(
                        "remote_addr",
                        "time_local",
                        "method",
                        "uri",
                        "protocol",
                        "status",
                        "bytes",
                        "referer",
                        "agent",
                        "forwarded_for",
                    ).map { it to it },
                    true,
                )
            Workload.ORDER_EXPORT ->
                Triple(
                    Format.Delimited(','),
                    listOf("id", "placed_at", "customer", "product", "quantity", "unit_price", "gift", "note").mapIndexed { i, name ->
                        name to i.toString()
                    },
                    true,
                )
            Workload.ORDER_API ->
                Triple(
                    Format.Json,
                    listOf(
                        "id" to "/id",
                        "status" to "/status",
                        "customer" to "/customer/id",
                        "city" to "/customer/address/city",
                        "first_sku" to "/items/0/sku",
                        "first_quantity" to "/items/0/quantity",
                        "total" to "/total",
                        "paid" to "/paid",
                        "created_at" to "/created_at",
                        "coupon" to "/coupon",
                    ),
                    false,
                )
            Workload.ORDER_EVENTS ->
                Triple(
                    Format.Kv(' ', '='),
                    listOf(
                        "id" to "id",
                        "time" to "ts",
                        "customer" to "customer",
                        "amount" to "amount",
                        "paid" to "paid",
                        "channel" to "ch",
                        "note" to "note",
                    ),
                    false,
                )
        }
    val builder = ParserSpec.builder(format)
    for ((name, path) in fields) builder.field(name, path)
    if (emptyAsNone) builder.emptyAsNone()
    return builder.build()
}

private val STATUS_CLASSES =
    listOf("1" to "informational", "2" to "success", "3" to "redirection", "4" to "client_error", "5" to "server_error")

public fun mapperSpec(workload: Workload): MapperSpec {
    val rules =
        when (workload) {
            Workload.ACCESS_LOG ->
                listOf(
                    Rule("client", "forwarded_for").fallback("remote_addr").split(',', 0).trim(),
                    Rule("time", "time_local").timestamp(
                        listOf("[day]/[month repr:short]/[year]:[hour]:[minute]:[second] [offset_hour][offset_minute]"),
                    ),
                    Rule("path", "uri").split('?', 0),
                    Rule("http_version", "protocol").extract("""^HTTP/(\d(?:\.\d)?)${'$'}"""),
                    Rule("status_class", "status").extract("""^(\d)""").lookup(STATUS_CLASSES),
                    Rule("user_agent", "agent"),
                    Rule.constant("site", "web-01"),
                )
            Workload.ORDER_EXPORT ->
                listOf(
                    Rule("placed_at", "placed_at").timestamp(listOf("[year]-[month]-[day] [hour]:[minute]:[second]")),
                    Rule("gift", "gift").lookup(listOf("yes" to "true", "no" to "false")),
                )
            Workload.ORDER_API -> emptyList()
            Workload.ORDER_EVENTS -> listOf(Rule("channel", "channel").lookup(listOf("w" to "web", "s" to "store")))
        }
    val builder = MapperSpec.builder(workload.schema)
    for (rule in rules) builder.rule(rule)
    return builder.build()
}

public fun respSpec(workload: Workload): RespSpec = RespSpec.builder(workload.schema).build()

public fun pipeline(workload: Workload): Pipeline = Pipeline.fromSpecs(Config.fromYaml(workload.configYaml).build(Registry()))

/**
 * The inputs of one benchmark case, with the total length of their raw
 * records: one case per record size (`record/100B`, `record/10KiB`,
 * `record/1MiB`) and per batch size (`batch/1MiB`, `batch/16MiB`).
 */
public class Case<T>(
    public val name: String,
    public val inputs: List<T>,
    public val rawBytes: Long,
)

public val CASE_NAMES: List<String> = Size.entries.map { "record/${it.label}" } + BATCHES.map { "batch/${it.first}" }

public fun <T> case(
    workload: Workload,
    name: String,
    input: (Int, Size) -> T,
): Case<T> {
    val size = Size.entries.find { name == "record/${it.label}" }
    if (size != null) {
        return Case(name, size.indices.map { input(it, size) }, size.indices.sumOf { workload.raw(it, size).length.toLong() })
    }
    val bytes = BATCHES.first { name == "batch/${it.first}" }.second
    val raws = batch(workload, bytes)
    return Case(name, raws.indices.map { input(it, Size.SMALL) }, raws.sumOf { it.length.toLong() })
}

public fun workload(format: String): Workload = Workload.entries.first { it.format == format }

/** Sizes of the generated configurations. */
public val WIDE_SIZES: List<Pair<String, Int>> = listOf("10KiB" to (10 shl 10), "1MiB" to (1 shl 20))

public class ConfigText(
    public val name: String,
    public val yaml: String,
    public val json: String?,
)

/** The configuration of each workload, then generated configurations of each of [WIDE_SIZES]. */
public fun configTexts(): List<ConfigText> {
    val workloads = Workload.entries.map { ConfigText(it.format, it.configYaml, null) }
    val wide =
        WIDE_SIZES.map { (label, bytes) ->
            var low = 1
            var high = bytes
            while (low < high) {
                val middle = (low + high) / 2
                if (wideYaml(middle).length < bytes) low = middle + 1 else high = middle
            }
            ConfigText("wide/$label", wideYaml(low), wideJson(low))
        }
    return workloads + wide
}

/** A kv configuration of `width` string fields, each read from its own key and trimmed. */
public fun wideYaml(width: Int): String =
    buildString {
        append("schemas:\n  - name: wide\n    version: 1\n    fields:\n")
        for (i in 0 until width) append("      - {name: field_$i, type: string}\n")
        append("\nparser:\n  format: kv\n  pair_delimiter: \" \"\n  key_value_delimiter: \"=\"\n  fields:\n")
        for (i in 0 until width) append("    field_$i: key_$i\n")
        append("\nmapper:\n  schema: {name: wide, version: 1}\n  rules:\n")
        for (i in 0 until width) append("    - target: field_$i\n      from: field_$i\n      via:\n        - trim\n")
        append("\nresp:\n  schema: {name: wide, version: 1}\n")
    }

/** The configuration of [wideYaml] in JSON. */
public fun wideJson(width: Int): String {
    val fields = (0 until width).joinToString(",") { "{\"name\":\"field_$it\",\"type\":\"string\"}" }
    val keys = (0 until width).joinToString(",") { "\"field_$it\":\"key_$it\"" }
    val rules = (0 until width).joinToString(",") { "{\"target\":\"field_$it\",\"from\":\"field_$it\",\"via\":[\"trim\"]}" }
    return "{\"schemas\":[{\"name\":\"wide\",\"version\":1,\"fields\":[$fields]}],\"parser\":{\"format\":\"kv\"," +
        "\"pair_delimiter\":\" \",\"key_value_delimiter\":\"=\",\"fields\":{$keys}},\"mapper\":{\"schema\":" +
        "{\"name\":\"wide\",\"version\":1},\"rules\":[$rules]},\"resp\":{\"schema\":{\"name\":\"wide\",\"version\":1}}}"
}

/** Field counts of the core benchmarks' records and schemas. */
public val WIDTHS: List<Int> = listOf(8, 64, 512)

public fun fieldNames(width: Int): List<String> = (0 until width).map { "field_$it" }

public fun wideSchema(width: Int): OutputSchema {
    val builder = OutputSchema.builder("wide", 1)
    for (name in fieldNames(width)) builder.field(Field(name, Type.STRING))
    return builder.build()
}
