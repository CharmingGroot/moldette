package io.github.charminggroot.moldette.resp

import io.github.charminggroot.moldette.core.EmptiedField
import io.github.charminggroot.moldette.core.Mapped
import io.github.charminggroot.moldette.core.OutputSchema
import io.github.charminggroot.moldette.core.Response
import io.github.charminggroot.moldette.core.StatusCounts

/** Turns [Mapped] records into a [Response] for one output schema. */
@ConsistentCopyVisibility
public data class RespSpec private constructor(
    public val schema: OutputSchema,
    private val strict: Boolean,
) {
    /**
     * Returns [Response.MissingRequired] with every required, non-deprecated
     * field absent from `mapped`, in schema order, and the emptied fields.
     * Otherwise, in strict mode, returns [Response.Emptied] with the emptied
     * fields. Emptied fields are in schema order, followed by those outside
     * the schema in reported order. Otherwise returns [Response.Ok] with
     * `mapped` unchanged, emptied fields included.
     */
    public fun respond(mapped: Mapped): Response {
        val missing =
            schema.fields
                .filter { it.isRequired && !it.isDeprecated && mapped.get(it.name) == null }
                .map { it.name }
        if (missing.isNotEmpty()) {
            return Response.MissingRequired(missing, emptiedFields(mapped))
        }
        if (strict) {
            val emptied = emptiedFields(mapped)
            if (emptied.isNotEmpty()) {
                return Response.Emptied(emptied)
            }
        }
        return Response.Ok(mapped)
    }

    /**
     * Responds to each record in input order, as [respond] does, and counts
     * the responses per status.
     */
    public fun respondBatch(records: Iterable<Mapped>): Pair<List<Response>, StatusCounts> {
        val responses = records.map(::respond)
        return responses to StatusCounts.of(responses)
    }

    private fun emptiedFields(mapped: Mapped): List<EmptiedField> {
        val reported = mapped.emptied
        val emptied = schema.fields.mapNotNullTo(ArrayList()) { field -> reported.firstOrNull { it.name == field.name } }
        for (field in reported) {
            if (schema.field(field.name) == null && emptied.none { it.name == field.name }) {
                emptied.add(field)
            }
        }
        return emptied
    }

    public class Builder internal constructor(
        private val schema: OutputSchema,
    ) {
        private var strict = false

        /** Fails records with emptied fields as [Response.Emptied]. Meant for tests (#5). */
        public fun strict(): Builder = apply { strict = true }

        public fun build(): RespSpec = RespSpec(schema, strict)
    }

    public companion object {
        @JvmStatic
        public fun builder(schema: OutputSchema): Builder = Builder(schema)
    }
}
