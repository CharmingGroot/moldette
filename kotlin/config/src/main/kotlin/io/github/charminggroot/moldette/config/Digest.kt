package io.github.charminggroot.moldette.config

import io.github.charminggroot.moldette.core.Type
import io.github.charminggroot.moldette.mapper.Comparison
import io.github.charminggroot.moldette.parser.ValueEnd
import java.nio.ByteBuffer
import java.nio.ByteOrder
import java.security.MessageDigest

// The bytes the Rust implementation hashes, so that digests are equal; see #158.

internal fun digest(config: Config): String {
    val encoder = Encoder()
    encoder.config(config)
    val hex = encoder.finish().joinToString("") { "%02x".format(it) }
    return "sha256:$hex"
}

private class Encoder {
    private val sha256 = MessageDigest.getInstance("SHA-256")
    private val number = ByteBuffer.allocate(8).order(ByteOrder.LITTLE_ENDIAN)

    fun finish(): ByteArray = sha256.digest()

    private fun tag(tag: Int) = sha256.update(tag.toByte())

    private fun number(value: Long) {
        number.clear()
        number.putLong(value)
        sha256.update(number.array())
    }

    private fun flag(value: Boolean) = tag(if (value) 1 else 0)

    private fun text(text: String) {
        val bytes = text.toByteArray(Charsets.UTF_8)
        number(bytes.size.toLong())
        sha256.update(bytes)
    }

    private fun <T> list(
        items: List<T>,
        encode: (T) -> Unit,
    ) {
        number(items.size.toLong())
        items.forEach(encode)
    }

    private fun <T : Any> option(
        item: T?,
        encode: (T) -> Unit,
    ) {
        if (item == null) {
            tag(0)
        } else {
            tag(1)
            encode(item)
        }
    }

    private fun pairs(pairs: List<Pair<String, String>>) =
        list(pairs) { (key, value) ->
            text(key)
            text(value)
        }

    fun config(config: Config) {
        list(config.schemas, ::schema)
        option(config.parser, ::parser)
        option(config.mapper, ::mapper)
        option(config.resp, ::resp)
        config.limits?.let(::limits)
    }

    private fun limits(section: LimitsSection) {
        val kib = section.regexSizeKib
        if (kib != null) {
            tag(2)
            number(kib)
        } else {
            option(section.regexSizeMib, ::number)
        }
        option(section.regexCacheMib, ::number)
        option(section.classifyCacheMib, ::number)
        section.backtrackSteps?.let(::number)
    }

    private fun schema(entry: SchemaEntry) {
        text(entry.name)
        number(entry.version)
        list(entry.fields, ::field)
    }

    private fun field(entry: FieldEntry) {
        text(entry.name)
        val scalar =
            when (entry.type) {
                Type.STRING -> 0
                Type.INT -> 1
                Type.FLOAT -> 2
                Type.BOOL -> 3
                Type.TIMESTAMP -> 4
                Type.IP -> 5
            }
        tag(if (entry.isList) scalar + 6 else scalar)
        flag(entry.isRequired)
        flag(entry.isDeprecated)
        if (entry.isList) option(entry.maxItems) { number(it.toLong()) }
    }

    private fun parser(section: ParserSection) {
        format(section.format)
        pairs(section.fields)
        list(section.bodies, ::body)
        tag(
            (if (section.isEmptyAsNone) 1 else 0) +
                (if (section.noneValues.isEmpty()) 0 else 2) +
                (if (section.ignored.isEmpty()) 0 else 4) +
                (if (section.columns.isEmpty()) 0 else 8) +
                (if (section.hasHeader) 16 else 0) +
                (if (section.valueEnd == ValueEnd.NEXT_KEY) 32 else 0),
        )
        for (texts in listOf(section.noneValues, section.ignored, section.columns)) {
            if (texts.isNotEmpty()) list(texts, ::text)
        }
    }

    private fun format(format: FormatEntry) {
        when (format) {
            FormatEntry.Json -> tag(0)
            is FormatEntry.Delimited -> {
                tag(1)
                number(format.delimiter.toLong())
            }
            is FormatEntry.Regex -> {
                tag(2)
                text(format.pattern)
            }
            is FormatEntry.Kv -> {
                tag(3)
                number(format.pairDelimiter.toLong())
                number(format.keyValueDelimiter.toLong())
            }
            FormatEntry.Text -> tag(5)
            is FormatEntry.Custom -> {
                tag(4)
                text(format.name)
                arguments(format.arguments)
            }
        }
    }

    private fun body(entry: BodyEntry) {
        text(entry.path)
        parser(entry.parser)
    }

    private fun mapper(section: MapperSection) {
        schemaRef(section.schema)
        list(section.rules, ::rule)
        tag((if (section.isExplicitRules) 1 else 0) + (if (section.classifiers.isEmpty()) 0 else 2))
        if (section.classifiers.isNotEmpty()) list(section.classifiers, ::classifier)
    }

    private fun classifier(entry: ClassifierEntry) {
        source(entry.source)
        list(entry.via, ::op)
        list(entry.fields, ::text)
        list(entry.rules) { rule ->
            option(rule.pattern, ::text)
            option(rule.condition, ::condition)
            pairs(rule.values)
        }
        pairs(entry.default)
    }

    private fun source(source: SourceEntry) {
        when (source) {
            is SourceEntry.From -> {
                tag(0)
                text(source.name)
            }
            is SourceEntry.Coalesce -> {
                tag(1)
                list(source.names, ::text)
            }
            is SourceEntry.Constant -> {
                tag(2)
                text(source.value)
            }
            is SourceEntry.Template -> {
                tag(3)
                text(source.template)
            }
            is SourceEntry.Candidates -> {
                tag(4)
                list(source.candidates, ::candidate)
            }
        }
    }

    private fun candidate(entry: CandidateEntry) {
        source(entry.source)
        list(entry.via, ::op)
    }

    private fun schemaRef(reference: SchemaRef) {
        text(reference.name)
        number(reference.version)
    }

    private fun rule(entry: RuleEntry) {
        text(entry.target)
        val withDefault = if (entry.default != null) 3 else 0
        val simple = (entry.condition as? ConditionEntry.Test)?.takeIf { it.via.isEmpty() }
        val withCondition =
            when {
                entry.condition == null -> 0
                simple != null -> 8
                else -> 16
            }
        when (val source = entry.source) {
            is SourceEntry.From -> {
                tag(withCondition + withDefault)
                text(source.name)
            }
            is SourceEntry.Coalesce -> {
                tag(withCondition + withDefault + 1)
                list(source.names, ::text)
            }
            is SourceEntry.Constant -> {
                tag(withCondition + withDefault + 2)
                text(source.value)
            }
            is SourceEntry.Template -> {
                tag(withCondition + 6 + withDefault / 3)
                text(source.template)
            }
            is SourceEntry.Candidates -> {
                tag(24 + withCondition / 4 + withDefault / 3)
                list(source.candidates, ::candidate)
            }
        }
        option(entry.fallback, ::text)
        list(entry.via, ::op)
        entry.default?.let(::text)
        if (simple != null) fieldTest(simple) else entry.condition?.let(::condition)
    }

    private fun condition(entry: ConditionEntry) {
        when (entry) {
            is ConditionEntry.Test -> {
                tag(if (entry.via.isEmpty()) 0 else 3)
                if (entry.via.isNotEmpty()) list(entry.via, ::op)
                fieldTest(entry)
            }
            is ConditionEntry.All -> {
                tag(1)
                list(entry.conditions, ::condition)
            }
            is ConditionEntry.Any -> {
                tag(2)
                list(entry.conditions, ::condition)
            }
        }
    }

    private fun fieldTest(entry: ConditionEntry.Test) {
        text(entry.field)
        when (val test = entry.test) {
            is TestEntry.Equals -> {
                tag(0)
                text(test.text)
            }
            is TestEntry.In -> {
                tag(1)
                list(test.texts, ::text)
            }
            is TestEntry.Matches -> {
                tag(2)
                text(test.pattern)
            }
            is TestEntry.Exists -> {
                tag(3)
                flag(test.isExpected)
            }
            is TestEntry.Compare -> {
                tag(
                    when (test.comparison) {
                        Comparison.GREATER -> 4
                        Comparison.GREATER_OR_EQUAL -> 5
                        Comparison.LESS -> 6
                        Comparison.LESS_OR_EQUAL -> 7
                    },
                )
                text(test.number)
            }
        }
    }

    private fun op(op: OpEntry) {
        when (op) {
            OpEntry.Trim -> tag(0)
            is OpEntry.Split -> {
                tag(if (op.index == null) 10 else 1)
                number(op.separator.toLong())
                op.index?.let { number(it.toLong()) }
            }
            is OpEntry.Extract -> {
                tag(2)
                text(op.pattern)
            }
            is OpEntry.Replace -> {
                tag(12)
                text(op.pattern)
                text(op.with)
            }
            is OpEntry.Lookup -> {
                if (op.default == null && !op.isKeepUnmatched) {
                    tag(3)
                    pairs(op.table)
                } else {
                    tag(8)
                    pairs(op.table)
                    option(op.default, ::text)
                    flag(op.isKeepUnmatched)
                }
            }
            is OpEntry.Timestamp -> {
                if (op.timeZone != null) {
                    tag(11)
                    list(op.formats, ::text)
                    option(op.year) { text(it.toString()) }
                    option(op.offset, ::text)
                    text(op.timeZone)
                } else if (op.year == null && op.offset == null) {
                    tag(4)
                    list(op.formats, ::text)
                } else {
                    tag(7)
                    list(op.formats, ::text)
                    option(op.year) { text(it.toString()) }
                    option(op.offset, ::text)
                }
            }
            is OpEntry.Classify -> {
                tag(9)
                pairs(op.rules)
                option(op.default, ::text)
            }
            OpEntry.EmptyAsNone -> tag(5)
            OpEntry.Lowercase -> tag(13)
            OpEntry.Uppercase -> tag(14)
            is OpEntry.Custom -> {
                tag(6)
                text(op.name)
                arguments(op.arguments)
            }
        }
    }

    private fun resp(section: RespSection) {
        schemaRef(section.schema)
        flag(section.isStrict)
    }

    private fun arguments(arguments: Arguments) = entries(arguments.entries)

    private fun entries(entries: List<Entry>) =
        list(entries) { (key, node) ->
            text(key.text)
            node(node)
        }

    private fun node(node: Node) {
        when (val value = node.value) {
            is NodeValue.Map -> {
                tag(0)
                entries(value.entries)
            }
            is NodeValue.Sequence -> {
                tag(1)
                list(value.items, ::node)
            }
            is NodeValue.Plain -> {
                tag(2)
                text(value.text)
            }
            is NodeValue.Text -> {
                tag(3)
                text(value.text)
            }
            is NodeValue.Number -> {
                tag(4)
                text(value.text)
            }
            is NodeValue.Bool -> {
                tag(5)
                flag(value.value)
            }
            NodeValue.Null -> tag(6)
        }
    }
}
