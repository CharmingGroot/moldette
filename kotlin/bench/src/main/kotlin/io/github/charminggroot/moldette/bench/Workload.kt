package io.github.charminggroot.moldette.bench

import io.github.charminggroot.moldette.core.Field
import io.github.charminggroot.moldette.core.FieldRecord
import io.github.charminggroot.moldette.core.Mapped
import io.github.charminggroot.moldette.core.OutputSchema
import io.github.charminggroot.moldette.core.Timestamp
import io.github.charminggroot.moldette.core.Type
import io.github.charminggroot.moldette.core.Value
import java.io.File
import java.net.InetAddress
import java.util.Locale

// The workloads of `rust/benches/support`, generated the same way so that both
// implementations run on the same records; see #64.

private const val NOV_18_2026 = 1_794_960_000L
private const val PLUS_NINE_HOURS = 9 * 3600

/**
 * Size of one record. `SMALL` is the natural size of a workload record,
 * between about 70 B and 250 B; the others pad one text field.
 */
public enum class Size(
    public val label: String,
    private val bytes: Int?,
) {
    SMALL("100B", null),
    MEDIUM("10KiB", 10 shl 10),
    LARGE("1MiB", 1 shl 20),
    ;

    /** Record indices a benchmark of this size runs on each iteration. */
    public val indices: IntRange get() = if (this == LARGE) 0 until 4 else 0 until 16

    internal fun padding(unpadded: Int): String = bytes?.let { "x".repeat(maxOf(0, it - unpadded)) } ?: ""
}

/** Total sizes of a batch of `SMALL` records. */
public val BATCHES: List<Pair<String, Int>> = listOf("1MiB" to (1 shl 20), "16MiB" to (16 shl 20))

/** One record shape per parser format. */
public enum class Workload(
    /** The parser format that reads the records. */
    public val format: String,
) {
    /** nginx access log line, read by `regex`. */
    ACCESS_LOG("regex"),

    /** Order CSV row, read by `delimited`. */
    ORDER_EXPORT("delimited"),

    /** Order API response body, read by `json`. */
    ORDER_API("json"),

    /** Order event line, read by `kv`. */
    ORDER_EVENTS("kv"),
    ;

    public val schema: OutputSchema
        get() {
            val (name, fields) =
                when (this) {
                    ACCESS_LOG ->
                        "access" to
                            listOf(
                                Triple("client", Type.IP, true),
                                Triple("time", Type.TIMESTAMP, true),
                                Triple("method", Type.STRING, false),
                                Triple("path", Type.STRING, false),
                                Triple("http_version", Type.STRING, false),
                                Triple("status", Type.INT, true),
                                Triple("status_class", Type.STRING, false),
                                Triple("bytes", Type.INT, false),
                                Triple("user_agent", Type.STRING, false),
                                Triple("referer", Type.STRING, false),
                                Triple("site", Type.STRING, false),
                            )
                    ORDER_EXPORT ->
                        "order_line" to
                            listOf(
                                Triple("id", Type.STRING, true),
                                Triple("placed_at", Type.TIMESTAMP, true),
                                Triple("customer", Type.STRING, false),
                                Triple("product", Type.STRING, false),
                                Triple("quantity", Type.INT, true),
                                Triple("unit_price", Type.FLOAT, false),
                                Triple("gift", Type.BOOL, false),
                                Triple("note", Type.STRING, false),
                            )
                    ORDER_API ->
                        "order" to
                            listOf(
                                Triple("id", Type.STRING, true),
                                Triple("status", Type.STRING, false),
                                Triple("customer", Type.STRING, false),
                                Triple("city", Type.STRING, false),
                                Triple("first_sku", Type.STRING, false),
                                Triple("first_quantity", Type.INT, false),
                                Triple("total", Type.FLOAT, true),
                                Triple("paid", Type.BOOL, false),
                                Triple("created_at", Type.TIMESTAMP, true),
                                Triple("coupon", Type.STRING, false),
                            )
                    ORDER_EVENTS ->
                        "order_event" to
                            listOf(
                                Triple("id", Type.STRING, true),
                                Triple("time", Type.TIMESTAMP, true),
                                Triple("customer", Type.STRING, false),
                                Triple("amount", Type.FLOAT, true),
                                Triple("paid", Type.BOOL, false),
                                Triple("channel", Type.STRING, false),
                                Triple("note", Type.STRING, false),
                            )
                }
            val builder = OutputSchema.builder(name, 1)
            for ((field, type, required) in fields) builder.field(Field(field, type).let { if (required) it.required() else it })
            return builder.build()
        }

    /** The configuration that builds the parser, mapper and resp specs of this workload. */
    public val configYaml: String
        get() =
            repositoryFile(
                when (this) {
                    ACCESS_LOG -> "rust/crates/moldette-config/tests/fixtures/nginx_access.yaml"
                    ORDER_EXPORT -> "rust/crates/moldette-config/tests/fixtures/order_export.yaml"
                    ORDER_API -> "rust/crates/moldette-config/tests/fixtures/order_api.yaml"
                    ORDER_EVENTS -> "rust/benches/support/data/order_events.yaml"
                },
            )

    /** Record `i` as raw text. */
    public fun raw(
        i: Int,
        size: Size,
    ): String = shape(i, padding(i, size)).raw

    /** Record `i` as the parser returns it. */
    public fun fields(
        i: Int,
        size: Size,
    ): FieldRecord = record(shape(i, padding(i, size)).fields)

    /** Record `i` as the mapper returns it. */
    public fun mapped(
        i: Int,
        size: Size,
    ): Mapped {
        val mapped = Mapped()
        for ((name, value) in shape(i, padding(i, size)).mapped) mapped.insert(name, value)
        return mapped
    }

    private fun padding(
        i: Int,
        size: Size,
    ): String = size.padding(shape(i, "").raw.length)

    private fun shape(
        i: Int,
        padding: String,
    ): Shape =
        when (this) {
            ACCESS_LOG -> access(i, padding)
            ORDER_EXPORT -> export(i, padding)
            ORDER_API -> api(i, padding)
            ORDER_EVENTS -> event(i, padding)
        }
}

/** `SMALL` records of `workload` from index 0 until their total length reaches `bytes`. */
public fun batch(
    workload: Workload,
    bytes: Int,
): List<String> {
    val records = ArrayList<String>()
    var total = 0
    var i = 0
    while (total < bytes) {
        val record = workload.raw(i++, Size.SMALL)
        records.add(record)
        total += record.length
    }
    return records
}

/** A file of the repository, read from the module directory Gradle runs in. */
public fun repositoryFile(path: String): String = File(System.getProperty("moldette.repository", "../.."), path).readText()

private class Shape(
    val raw: String,
    val fields: List<Pair<String, String>>,
    val mapped: List<Pair<String, Value>>,
)

private class Clock(
    i: Int,
) {
    val hour = i / 3600 % 24
    val minute = i / 60 % 60
    val second = i % 60

    fun timestamp(offsetSeconds: Int): Value {
        val local = NOV_18_2026 + hour * 3600 + minute * 60 + second
        return Value.Timestamp(Timestamp.of(local - offsetSeconds, 0, offsetSeconds)!!)
    }

    fun time(): String = "%02d:%02d:%02d".format(Locale.ROOT, hour, minute, second)
}

private fun record(fields: List<Pair<String, String>>): FieldRecord {
    val record = FieldRecord()
    for ((name, value) in fields) record.insert(name, value)
    return record
}

private fun text(value: String): Value = Value.Str(value)

private fun float(text: String): Value = Value.Float(text.toDouble())

private fun cents(
    whole: Int,
    cents: Int,
): String = "$whole.%02d".format(Locale.ROOT, cents)

private const val REFERER = "https://shop.example/cart"
private const val AGENT = "Mozilla/5.0 (X11; Linux x86_64)"

private fun access(
    i: Int,
    padding: String,
): Shape {
    val clock = Clock(i)
    val (method, protocol, version) = listOf(Triple("GET", "HTTP/1.1", "1.1"), Triple("POST", "HTTP/2.0", "2.0"))[i % 2]
    val (status, statusClass) =
        listOf(200 to "success", 201 to "success", 304 to "redirection", 404 to "client_error", 500 to "server_error")[i % 5]
    val remoteAddr = "203.0.113.${i % 254 + 1}"
    val client = if (i % 3 == 0) remoteAddr else "198.51.100.${i % 250}"
    val forwardedFor = if (i % 3 == 0) "-" else "$client, 203.0.113.${i % 200}"
    val timeLocal = "18/Nov/2026:${clock.time()} +0000"
    val uri = "/orders?id=A-$i$padding"
    val bytes = i * 37 % 8192
    return Shape(
        raw = "$remoteAddr - - [$timeLocal] \"$method $uri $protocol\" $status $bytes \"$REFERER\" \"$AGENT\" \"$forwardedFor\"",
        fields =
            listOf(
                "remote_addr" to remoteAddr,
                "time_local" to timeLocal,
                "method" to method,
                "uri" to uri,
                "protocol" to protocol,
                "status" to status.toString(),
                "bytes" to bytes.toString(),
                "referer" to REFERER,
                "agent" to AGENT,
                "forwarded_for" to forwardedFor,
            ),
        mapped =
            listOf(
                "client" to Value.Ip(InetAddress.getByName(client)),
                "time" to clock.timestamp(0),
                "method" to text(method),
                "path" to text("/orders"),
                "http_version" to text(version),
                "status" to Value.Int(status.toLong()),
                "status_class" to text(statusClass),
                "bytes" to Value.Int(bytes.toLong()),
                "user_agent" to text(AGENT),
                "referer" to text(REFERER),
                "site" to text("web-01"),
            ),
    )
}

private fun csvField(value: String): String = if (',' in value || '"' in value) "\"" + value.replace("\"", "\"\"") + "\"" else value

private fun export(
    i: Int,
    padding: String,
): Shape {
    val clock = Clock(i)
    val id = "A-$i"
    val placedAt = "2026-11-18 ${clock.time()}"
    val customer = "C-${i % 500}"
    val product = listOf("Notebook", "Desk lamp, brass", "Pencil set")[i % 3]
    val quantity = i % 9 + 1
    val unitPrice = cents(i % 90 + 1, i % 100)
    val gift = i % 2 == 0
    val note = listOf("", "Leave at the \"side\" door", "gift wrap")[i % 3] + padding
    val giftText = if (gift) "yes" else "no"
    val fields =
        mutableListOf(
            "id" to id,
            "placed_at" to placedAt,
            "customer" to customer,
            "product" to product,
            "quantity" to quantity.toString(),
            "unit_price" to unitPrice,
            "gift" to giftText,
        )
    val mapped =
        mutableListOf(
            "id" to text(id),
            "placed_at" to clock.timestamp(0),
            "customer" to text(customer),
            "product" to text(product),
            "quantity" to Value.Int(quantity.toLong()),
            "unit_price" to float(unitPrice),
            "gift" to Value.Bool(gift),
        )
    if (note.isNotEmpty()) {
        fields.add("note" to note)
        mapped.add("note" to text(note))
    }
    return Shape(
        raw = listOf(id, placedAt, customer, csvField(product), quantity, unitPrice, giftText, csvField(note)).joinToString(","),
        fields = fields,
        mapped = mapped,
    )
}

private fun api(
    i: Int,
    padding: String,
): Shape {
    val clock = Clock(i)
    val id = "A-$i"
    val status = listOf("paid", "pending", "on hold")[i % 3]
    val customer = "C-${i % 500}"
    val city = if (i % 4 != 0) "City ${i % 40}" else null
    val firstSku = "S-${i % 64}"
    val firstQuantity = i % 5 + 1
    val secondSku = "S-${i % 32}"
    val total = cents(i % 200 + 1, i % 100)
    val paid = i % 2 == 0
    val createdAt = "2026-11-18T${clock.time()}Z"
    val coupon = "C${i % 10}$padding"
    val page = i % 7
    val address = if (city == null) "null" else "{\"city\":\"$city\"}"
    val fields =
        mutableListOf(
            "id" to id,
            "status" to status,
            "customer" to customer,
            "first_sku" to firstSku,
            "first_quantity" to firstQuantity.toString(),
            "total" to total,
            "paid" to paid.toString(),
            "created_at" to createdAt,
            "coupon" to coupon,
        )
    val mapped =
        mutableListOf(
            "id" to text(id),
            "status" to text(status),
            "customer" to text(customer),
            "first_sku" to text(firstSku),
            "first_quantity" to Value.Int(firstQuantity.toLong()),
            "total" to float(total),
            "paid" to Value.Bool(paid),
            "created_at" to clock.timestamp(0),
            "coupon" to text(coupon),
        )
    if (city != null) {
        fields.add("city" to city)
        mapped.add("city" to text(city))
    }
    return Shape(
        raw =
            "{\"id\":\"$id\",\"status\":\"$status\",\"customer\":{\"id\":\"$customer\",\"address\":$address}," +
                "\"items\":[{\"sku\":\"$firstSku\",\"quantity\":$firstQuantity},{\"sku\":\"$secondSku\",\"quantity\":1}]," +
                "\"total\":$total,\"paid\":$paid,\"created_at\":\"$createdAt\",\"coupon\":\"$coupon\",\"meta\":{\"page\":$page}}",
        fields = fields,
        mapped = mapped,
    )
}

private fun event(
    i: Int,
    padding: String,
): Shape {
    val clock = Clock(i)
    val id = "E-$i"
    val time = "2026-11-18T${clock.time()}+09:00"
    val customer = "C-${i % 500}"
    val amount = cents(i % 300 + 1, i % 100)
    val paid = i % 2 == 0
    val (channelKey, channel) = listOf("w" to "web", "s" to "store")[i % 2]
    val note = "n$padding"
    return Shape(
        raw = "id=$id ts=$time customer=$customer amount=$amount paid=$paid ch=$channelKey note=$note",
        fields =
            listOf(
                "id" to id,
                "time" to time,
                "customer" to customer,
                "amount" to amount,
                "paid" to paid.toString(),
                "channel" to channelKey,
                "note" to note,
            ),
        mapped =
            listOf(
                "id" to text(id),
                "time" to clock.timestamp(PLUS_NINE_HOURS),
                "customer" to text(customer),
                "amount" to float(amount),
                "paid" to Value.Bool(paid),
                "channel" to text(channel),
                "note" to text(note),
            ),
    )
}
