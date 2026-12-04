package io.github.charminggroot.moldette.config

import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFailsWith

class RegistryTest {
    @Test
    fun readsCallerDefinedArgumentsWithKeyPathAndPosition() {
        val registry = registry()
        val cases =
            listOf(
                Triple(
                    FIXED_ORDERS.replace("width: 8", "widht: 8"),
                    LoadErrorKind.MissingKey("width"),
                    "mapper.rules[0].via[0].pad" to (20 to 16),
                ),
                Triple(
                    FIXED_ORDERS.replace("width: 8", "width: wide"),
                    LoadErrorKind.TypeMismatch(ValueKind.INTEGER),
                    "mapper.rules[0].via[0].pad.width" to (20 to 24),
                ),
                Triple(
                    FIXED_ORDERS.replace("width: 8", "width: 0"),
                    spec(invalidArgument("pad.width", "0")),
                    "mapper.rules[0].via[0].pad.width" to (20 to 24),
                ),
                Triple(
                    FIXED_ORDERS.replace("fill: \"0\"", "fill: \"00\""),
                    LoadErrorKind.TypeMismatch(ValueKind.CHARACTER),
                    "mapper.rules[0].via[0].pad.fill" to (20 to 33),
                ),
                Triple(
                    FIXED_ORDERS.replace("[6, 8, 8]", "[6, eight, 8]"),
                    LoadErrorKind.TypeMismatch(ValueKind.INTEGER),
                    "parser.widths[1]" to (12 to 15),
                ),
                Triple(
                    FIXED_ORDERS.replace("[6, 8, 8]", "[6, 0, 8]"),
                    spec(invalidArgument("fixed_width.widths", "0")),
                    "parser.widths[1]" to (12 to 15),
                ),
                Triple(
                    FIXED_ORDERS.replace("[6, 8, 8]", "6"),
                    LoadErrorKind.TypeMismatch(ValueKind.SEQUENCE),
                    "parser.widths" to (12 to 11),
                ),
                Triple(
                    FIXED_ORDERS.replace("paid: settled", "paid: [settled]"),
                    LoadErrorKind.TypeMismatch(ValueKind.STRING),
                    "mapper.rules[1].via[0].replace.pairs.paid" to (24 to 35),
                ),
                Triple(
                    FIXED_ORDERS.replace("{pairs: {paid: settled, open: pending}}", "{pairs: [paid]}"),
                    LoadErrorKind.TypeMismatch(ValueKind.MAP),
                    "mapper.rules[1].via[0].replace.pairs" to (24 to 28),
                ),
            )
        for ((text, kind, located) in cases) {
            val (path, position) = located
            assertEquals(Triple(kind, path, position), location(buildError(text, registry)), path)
        }
    }

    @Test
    fun rejectsArgumentsTheConstructorDoesNotRead() {
        val registry = registry()
        assertEquals(
            Triple(LoadErrorKind.UnknownKey("fil"), "mapper.rules[0].via[0].pad", 20 to 27),
            location(buildError(FIXED_ORDERS.replace("width: 8, fill", "width: 8, fil"), registry)),
        )
        assertEquals(
            Triple(LoadErrorKind.UnknownKey("paddng"), "parser", 11 to 3),
            location(buildError(FIXED_ORDERS.replace("  padding:", "  paddng:"), registry)),
        )
        assertEquals(
            Triple(LoadErrorKind.MissingKey("widths"), "parser", 10 to 11),
            location(buildError(FIXED_ORDERS.replace("  widths:", "  width:"), registry)),
        )
        assertEquals(
            Triple(LoadErrorKind.UnknownKey("case"), "mapper.rules[1].via[1].upper", 25 to 19),
            location(buildError(FIXED_ORDERS.replace("- upper", "- upper: {case: title}"), registry)),
        )
    }

    @Test
    fun rejectsNamesMissingFromTheRegistry() {
        assertEquals(
            Triple(LoadErrorKind.UnknownFormat("fixed_width"), "parser", 10 to 11),
            location(buildError(FIXED_ORDERS, Registry())),
        )
        assertEquals(
            Triple(LoadErrorKind.UnknownOp("uper"), "mapper.rules[1].via[1].uper", 25 to 11),
            location(buildError(FIXED_ORDERS.replace("- upper", "- uper"), registry())),
        )
    }

    @Test
    fun rejectsConstructedNamesOtherThanTheRegisteredName() {
        val formats = Registry().format("fixed", ::fixedWidth)
        val err = buildError(FIXED_ORDERS.replace("format: fixed_width", "format: fixed"), formats)
        assertEquals(Triple(LoadErrorKind.NameMismatch("fixed", "fixed_width"), "parser.format", 10 to 11), location(err))
        assertEquals("parser.format: registered as `fixed` but named `fixed_width` at line 10, column 11", err.message)

        val ops = registry().op("shout") { Upper }
        assertEquals(
            Triple(LoadErrorKind.NameMismatch("shout", "upper"), "mapper.rules[1].via[1].shout", 25 to 11),
            location(buildError(FIXED_ORDERS.replace("- upper", "- shout"), ops)),
        )
    }

    @Test
    fun rejectsBuiltInAndRepeatedNames() {
        assertEquals("trim", assertFailsWith<RegistryException.BuiltInName> { Registry().op("trim", ::pad) }.name)
        assertEquals("json", assertFailsWith<RegistryException.BuiltInName> { Registry().format("json", ::fixedWidth) }.name)
        assertEquals("pad", assertFailsWith<RegistryException.DuplicateName> { registry().op("pad", ::pad) }.name)
        Registry().op("json", ::pad)
    }

    @Test
    fun registeringLeavesTheRegistryAsItWas() {
        val empty = Registry()
        empty.op("upper") { Upper }
        val config = """schemas: [{name: o, version: 1, fields: [{name: id, type: string}]}]
mapper: {schema: {name: o, version: 1}, rules: [{target: id, from: id, via: [upper]}]}
"""
        assertEquals(LoadErrorKind.UnknownOp("upper"), buildError(config, empty).kind)
    }
}
