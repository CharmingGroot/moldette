package io.github.charminggroot.moldette.mapper

import io.github.charminggroot.moldette.core.Context
import io.github.charminggroot.moldette.core.Field
import io.github.charminggroot.moldette.core.FieldRecord
import io.github.charminggroot.moldette.core.Mapped
import io.github.charminggroot.moldette.core.OutputSchema
import io.github.charminggroot.moldette.core.SpecException
import io.github.charminggroot.moldette.core.Type
import io.github.charminggroot.moldette.core.Value
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFailsWith
import kotlin.test.assertNull

class ClassifierTest {
    private fun builder(): MapperSpec.Builder =
        MapperSpec.builder(
            OutputSchema
                .builder("event", 1)
                .field(Field("code", Type.STRING))
                .field(Field("level", Type.INT))
                .field(Field("title", Type.STRING))
                .build(),
        )

    private fun messageClassifier(): Classifier =
        Classifier("message", listOf("code", "level"))
            .rule(ClassifierRule("disk.*full").value("code", "E-101").value("level", "3"))
            .rule(
                ClassifierRule("timed? ?out")
                    .`when`(Condition.equals("service", "payment"))
                    .value("code", "E-201")
                    .value("level", "4"),
            ).rule(
                ClassifierRule
                    .withoutPattern(Condition.compare("status", Comparison.GREATER_OR_EQUAL, "500"))
                    .value("code", "E-900"),
            ).default("code", "NONE")

    private fun record(vararg fields: Pair<String, String>): FieldRecord =
        FieldRecord().apply { for ((name, text) in fields) insert(name, text) }

    private fun codeAndLevel(mapped: Mapped): Pair<String?, Long?> =
        (mapped.get("code") as Value.Str?)?.value to (mapped.get("level") as Value.Int?)?.value

    @Test
    fun givesTheValuesOfTheFirstRuleThatApplies() {
        val spec = builder().classifier(messageClassifier()).build()
        for ((record, expected) in listOf(
            record("message" to "disk 1 full") to ("E-101" to 3L),
            record("message" to "time out", "service" to "payment") to ("E-201" to 4L),
            record("message" to "time out", "service" to "mail") to ("NONE" to null),
            record("message" to "time out", "status" to "503") to ("E-900" to null),
            record("status" to "503") to ("E-900" to null),
            record("status" to "200") to ("NONE" to null),
        )) {
            val mapped = spec.map(record)
            assertEquals(expected, codeAndLevel(mapped))
            assertEquals(emptyList(), mapped.emptied)
        }
    }

    @Test
    fun rulesReadTheValuesAsFields() {
        val spec =
            builder()
                .classifier(messageClassifier())
                .rule(Rule.template("title", "{code}: {message}").`when`(Condition.oneOf("code", listOf("E-101"))))
                .rule(Rule("level", "level").default("0"))
                .build()
        assertEquals(Value.Str("E-101: disk full"), spec.map(record("message" to "disk full")).get("title"))
        val other = spec.map(record("message" to "ready"))
        assertNull(other.get("title"))
        assertEquals("NONE" to 0L, codeAndLevel(other))
    }

    @Test
    fun readsTheTextFromATemplateAndThroughOps() {
        val byTemplate =
            Classifier.template("{service}/{message}", listOf("code")).rule(ClassifierRule("^mail/").value("code", "M"))
        val byOps =
            Classifier
                .coalesce(listOf("message", "text"), listOf("level"))
                .withOps(Ops().extract("""\[(\w+)\]""").lowercase())
                .rule(ClassifierRule("^warn$").value("level", "2"))
        val spec = builder().classifier(byTemplate).classifier(byOps).build()
        for ((record, expected) in listOf(
            record("service" to "mail", "message" to "[WARN] full") to ("M" to 2L),
            record("text" to "[WARN] full") to (null to 2L),
            record("message" to "WARN") to (null to null),
        )) {
            val mapped = spec.mapWithScratch(record, Context(), spec.scratch())
            assertEquals(expected, codeAndLevel(mapped))
            assertEquals(mapped, spec.map(record))
            assertEquals(mapped, spec.explain(record).first)
        }
    }

    @Test
    fun explainNamesTheRuleTheTestsAndTheValues() {
        val spec = builder().classifier(messageClassifier().withOps(Ops().trim())).build()
        val explain = spec.explain(record("message" to " time out ", "service" to "payment")).second
        val classifier = explain.classifiers.single()
        assertEquals(1, classifier.rule)
        assertEquals(listOf("code" to "E-201", "level" to "4"), classifier.values)
        assertEquals(listOf(Triple(1, "service", true)), classifier.conditions.map { Triple(it.rule, it.field, it.holds) })
        val read = classifier.reads.single()
        assertEquals(" time out ", read.text)
        assertEquals("time out", read.steps.single().output)
        assertEquals("E-201", explain.field("code")?.reads?.single()?.text)
    }

    @Test
    fun givesNoValueWhenThePatternsNeedMoreSteps() {
        val classifier =
            Classifier("message", listOf("code"))
                .rule(ClassifierRule("""(?=(a+))\1b""").value("code", "1"))
                .rule(ClassifierRule("^a").value("code", "2"))
                .default("code", "NONE")
        val spec = builder().classifier(classifier).backtrackSteps(200).build()
        for ((text, code) in listOf("aab" to "1", "ac" to "2", "a".repeat(500) to null)) {
            assertEquals(code, codeAndLevel(spec.map(record("message" to text))).first, text)
        }
    }

    @Test
    fun rejectsAClassifierThatIsNotValid() {
        val rule = ClassifierRule("a").value("code", "1")
        val valid = Classifier("message", listOf("code")).rule(rule)

        fun build(vararg classifiers: Classifier): MapperSpec = classifiers.fold(builder(), MapperSpec.Builder::classifier).build()
        for ((classifier, name, value) in listOf(
            Triple(Classifier("message", listOf("code")), "classifier.rules", ""),
            Triple(Classifier("message", emptyList()).rule(ClassifierRule("a")), "classifier.fields", ""),
            Triple(valid.rule(rule.value("kind", "1")), "classifier.values", "kind"),
            Triple(valid.rule(rule.value("code", "2")), "classifier.values", "code"),
            Triple(valid.default("kind", "1"), "classifier.default", "kind"),
            Triple(valid.withOps(Ops().splitAll(',')), "split.index", ""),
            Triple(Classifier.coalesce(emptyList(), listOf("code")).rule(rule), "coalesce.from", ""),
            Triple(Classifier.template("{", listOf("code")).rule(rule), "template", "{"),
        )) {
            val error = assertFailsWith<SpecException.InvalidArgument> { build(classifier) }
            assertEquals(name to value, error.name to error.value)
        }
        assertEquals("code", assertFailsWith<SpecException.DuplicateField> { build(valid, valid) }.name)
        assertFailsWith<SpecException.EmptyFieldName> { build(Classifier("message", listOf("code", "")).rule(rule)) }
        assertEquals(build(valid), build(valid.copyOfRules()))
        val error = assertFailsWith<SpecException.InvalidPattern> { build(valid.rule(ClassifierRule("(").value("code", "1"))) }
        assertEquals("classifier.pattern", error.name)
    }

    private fun Classifier.copyOfRules(): Classifier = rules.fold(Classifier("message", fields), Classifier::rule)

    @Test
    fun keepsACopyOfTheFieldsGiven() {
        val fields = mutableListOf("code")
        val classifier = Classifier("message", fields).rule(ClassifierRule("a").value("code", "1"))
        fields.clear()
        assertEquals("1" to null, codeAndLevel(builder().classifier(classifier).build().map(record("message" to "a"))))
    }
}
