package io.github.charminggroot.moldette.spec

import io.github.charminggroot.moldette.core.EmptiedField
import io.github.charminggroot.moldette.core.Explain
import io.github.charminggroot.moldette.core.ExplainClassifier
import io.github.charminggroot.moldette.core.ExplainCondition
import io.github.charminggroot.moldette.core.ExplainField
import io.github.charminggroot.moldette.core.ExplainRead
import io.github.charminggroot.moldette.core.ExplainSource
import io.github.charminggroot.moldette.core.ExplainStep
import io.github.charminggroot.moldette.core.Malformed
import io.github.charminggroot.moldette.core.Mapped
import io.github.charminggroot.moldette.core.Response
import io.github.charminggroot.moldette.core.Timestamp
import io.github.charminggroot.moldette.core.Value
import java.net.InetAddress
import kotlin.test.Test
import kotlin.test.assertEquals

class JsonTest {
    private fun json(value: Value): String = JsonValue(value).toJson()

    @Test
    fun responsesPutTheStatusFirstAndFieldsInSchemaOrder() {
        val mapped = Mapped()
        mapped.insert("id", Value.Str("A-1"))
        mapped.insert("amount", Value.Float(2.5))
        mapped.markEmptied("paid", "extract")
        val response = Response.Ok(mapped)
        assertEquals(
            """{"status":"ok","fields":{"id":"A-1","amount":2.5},"emptied":["paid"],"emptied_by":{"paid":"extract"}}""",
            JsonResponse(response).toJson(),
        )
        assertEquals(
            """{"status":"ok","fields":{"id":"A-1","amount":2.5},"emptied":["paid"],"emptied_by":{"paid":"extract"},"explain":null}""",
            JsonResponse.withExplain(response, null).toJson(),
        )
    }

    @Test
    fun responsesOtherThanOkNameTheirReasonOrFields() {
        val cases =
            listOf(
                Response.MissingRequired(listOf("id"), listOf(EmptiedField("id", "extract"), EmptiedField("paid", "type"))) to
                    """{"status":"missing_required","fields":["id"],"emptied":["id","paid"],"emptied_by":{"id":"extract","paid":"type"}}""",
                Response.Emptied(listOf(EmptiedField("total", "type"))) to
                    """{"status":"emptied","fields":["total"],"emptied_by":{"total":"type"}}""",
                Response.Malformed(Malformed("unexpected end")) to """{"status":"malformed","reason":"unexpected end"}""",
            )
        for ((response, expected) in cases) {
            assertEquals(expected, JsonResponse(response).toJson())
        }
    }

    @Test
    fun recordIsAddedBeforeExplainUnlessTheResponseIsOk() {
        val malformed = Response.Malformed(Malformed("unexpected end"))
        assertEquals(
            """{"status":"malformed","reason":"unexpected end","record":3,"explain":null}""",
            JsonResponse.withExplain(malformed, null).record(3).toJson(),
        )
        assertEquals("""{"status":"ok","fields":{},"emptied":[]}""", JsonResponse(Response.Ok(Mapped())).record(3).toJson())
    }

    @Test
    fun explainListsEachReadWithItsStepsAndValue() {
        val read = ExplainRead(ExplainSource.Field("total"), "12.50")
        read.push(ExplainStep("float", "12.5"))
        read.setValue(Value.Float(12.5))
        val total = ExplainField("total").apply { push(read) }
        val region = ExplainField("region").apply { push(ExplainRead(ExplainSource.Constant, null)) }
        val tags = ExplainField("tags").apply { push(ExplainRead.withElement(ExplainSource.Field("tags"), "gift", 1)) }
        val refund =
            ExplainField("refund").apply {
                pushCondition(ExplainCondition(0, "kind", "Charge").apply { push(ExplainStep("lowercase", "charge")) })
                pushCondition(ExplainCondition(1, "voided", null).apply { setHolds(true) })
            }
        val explain = Explain("order", 2).apply {
            push(total)
            push(region)
            push(tags)
            push(refund)
        }
        assertEquals(
            """{"fields":[{"name":"total","reads":[{"source":{"field":"total"},""" +
                """"steps":[{"op":"float","output":"12.5"}],"text":"12.50","value":12.5}]},""" +
                """{"name":"region","reads":[{"source":"constant","steps":[],"text":null,"value":null}]},""" +
                """{"name":"tags","reads":[{"element":1,"source":{"field":"tags"},"steps":[],"text":"gift","value":null}]},""" +
                """{"conditions":[{"field":"kind","holds":false,"rule":0,"steps":[{"op":"lowercase","output":"charge"}],"text":"Charge"},""" +
                """{"field":"voided","holds":true,"rule":1,"text":null}],"name":"refund","reads":[]}],""" +
                """"schema":"order","version":2}""",
            JsonExplain(explain).toJson(),
        )
        val response = Response.Ok(Mapped())
        assertEquals(
            """{"status":"ok","fields":{},"emptied":[],"explain":{"fields":[],"schema":"order","version":2}}""",
            JsonResponse.withExplain(response, Explain("order", 2)).toJson(),
        )
    }

    @Test
    fun explainListsClassifiersBeforeTheFields() {
        val classifier =
            ExplainClassifier().apply {
                push(ExplainRead(ExplainSource.Field("note"), " late ").apply { push(ExplainStep("trim", "late")) })
                pushCondition(ExplainCondition(2, "kind", "a").apply { setHolds(true) })
                setRule(2)
                pushValue("code", "E\"1")
                pushValue("level", "3")
            }
        val explain =
            Explain("order", 1).apply {
                pushClassifier(classifier)
                pushClassifier(ExplainClassifier())
            }
        assertEquals(
            """{"classifiers":[{"conditions":[{"field":"kind","holds":true,"rule":2,"text":"a"}],""" +
                """"reads":[{"source":{"field":"note"},"steps":[{"op":"trim","output":"late"}],"text":" late ","value":null}],""" +
                """"rule":2,"values":{"code":"E\"1","level":"3"}},{"reads":[],"rule":null,"values":{}}],""" +
                """"fields":[],"schema":"order","version":1}""",
            JsonExplain(explain).toJson(),
        )
    }

    private fun timestamp(
        seconds: Long,
        nanos: Int,
        offsetSeconds: Int,
    ): String = json(Value.Timestamp(Timestamp.of(seconds, nanos, offsetSeconds) ?: error("valid timestamp")))

    @Test
    fun timestampKeepsOffsetAndFractionInRfc3339() {
        assertEquals("\"2026-11-18T18:30:00.25+09:00\"", timestamp(1_794_994_200, 250_000_000, 9 * 3600))
    }

    @Test
    fun timestampOutsideRfc3339KeepsItsParts() {
        assertEquals("""{"nanos":0,"offset_seconds":30,"seconds":0}""", timestamp(0, 0, 30))
        assertEquals("""{"nanos":0,"offset_seconds":0,"seconds":253402300800}""", timestamp(253_402_300_800, 0, 0))
    }

    @Test
    fun nonFiniteFloatIsWrittenAsText() {
        assertEquals("\"NaN\"", json(Value.Float(Double.NaN)))
        assertEquals("\"-inf\"", json(Value.Float(Double.NEGATIVE_INFINITY)))
        assertEquals("2.5", json(Value.Float(2.5)))
    }

    @Test
    fun integersBooleansAndIpAddressesKeepTheirKind() {
        assertEquals("-7", json(Value.Int(-7)))
        assertEquals("false", json(Value.Bool(false)))
        assertEquals("\"2001:db8::1\"", json(Value.Ip(InetAddress.getByName("2001:db8::1"))))
        assertEquals("[80,443]", json(Value.List(listOf(Value.Int(80), Value.Int(443)))))
        assertEquals("[]", json(Value.List(emptyList())))
    }

    @Test
    fun loneSurrogatesAreEscaped() {
        assertEquals("\"a\\ud800b\\udc00😀\"", json(Value.Str("a\uD800b\uDC00😀")))
    }
}
