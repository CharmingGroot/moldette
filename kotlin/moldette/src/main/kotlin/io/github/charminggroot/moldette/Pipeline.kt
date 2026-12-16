package io.github.charminggroot.moldette

import io.github.charminggroot.moldette.config.Specs
import io.github.charminggroot.moldette.core.Context
import io.github.charminggroot.moldette.core.Explain
import io.github.charminggroot.moldette.core.Response
import io.github.charminggroot.moldette.core.StatusCounts
import io.github.charminggroot.moldette.mapper.MapperSpec
import io.github.charminggroot.moldette.parser.HeaderResult
import io.github.charminggroot.moldette.parser.ParseResult
import io.github.charminggroot.moldette.parser.ParserSpec
import io.github.charminggroot.moldette.resp.RespSpec
import java.util.Collections

/**
 * A parser, mapper and resp spec run in turn on each raw record (#2).
 * Immutable once built; callers share it and replace the reference to apply
 * new specs (#8).
 *
 * Cross-layer checks, such as the mapper and resp sharing one schema, belong
 * to `config` and are not repeated here (#3).
 */
public class Pipeline(
    private val parser: ParserSpec,
    private val mapper: MapperSpec,
    private val resp: RespSpec,
) {
    /**
     * Whether the first record of an input is a header, which goes to
     * [checkHeader] instead of a processing method (#125).
     */
    public val hasHeader: Boolean get() = parser.hasHeader

    /** Checks a header as [ParserSpec.checkHeader] does. */
    public fun checkHeader(raw: String): HeaderResult = parser.checkHeader(raw)

    /** Parses, maps and responds to one raw record with an empty [Context]. A record the parser cannot read gives [Response.Malformed]. */
    public fun process(raw: String): Response = processWith(raw, Context())

    /** Processes one raw record like [process] with what `context` tells about it. */
    public fun processWith(
        raw: String,
        context: Context,
    ): Response =
        when (val parsed = parser.parse(raw)) {
            is ParseResult.Ok -> resp.respond(mapper.mapWith(parsed.record, context))
            is ParseResult.Malformed -> Response.Malformed(parsed.malformed)
        }

    /**
     * Processes each raw record in input order, as [processWith] does, reusing
     * one set of regex matchers for all of them (#223). Each iteration of the
     * sequence has its own matchers, so the pipeline stays safe to share.
     */
    public fun processIter(
        raws: Iterable<String>,
        context: Context,
    ): Sequence<Response> =
        Sequence {
            val parse = parser.scratch()
            val map = mapper.scratch()
            raws
                .asSequence()
                .map { raw ->
                    when (val parsed = parser.parseWithScratch(raw, parse)) {
                        is ParseResult.Ok -> resp.respond(mapper.mapWithScratch(parsed.record, context, map))
                        is ParseResult.Malformed -> Response.Malformed(parsed.malformed)
                    }
                }.iterator()
        }

    /** Processes each raw record in input order, as [process] does, and counts the responses per status, malformed records included. */
    public fun processBatch(raws: Iterable<String>): Pair<List<Response>, StatusCounts> = processBatchWith(raws, Context())

    /** Processes a batch like [processBatch] with one `context` for every record. */
    public fun processBatchWith(
        raws: Iterable<String>,
        context: Context,
    ): Pair<List<Response>, StatusCounts> {
        val responses = processIter(raws, context).toList()
        return responses to StatusCounts.of(responses)
    }

    /**
     * Processes one raw record as [process] does and records how the mapper
     * filled each field (#39). The explain is `null` for a malformed record,
     * which never reaches the mapper.
     */
    public fun explain(raw: String): Pair<Response, Explain?> = explainWith(raw, Context())

    /** Explains one raw record like [explain] with what `context` tells about it. */
    public fun explainWith(
        raw: String,
        context: Context,
    ): Pair<Response, Explain?> =
        when (val parsed = parser.parse(raw)) {
            is ParseResult.Ok -> {
                val (mapped, explain) = mapper.explainWith(parsed.record, context)
                resp.respond(mapped) to explain
            }
            is ParseResult.Malformed -> Response.Malformed(parsed.malformed) to null
        }

    public companion object {
        /**
         * Uses the parser, mapper and resp specs of `specs`, which have passed
         * the cross-layer checks of `Config.build`. Fails with every section of
         * the three that is missing (#66).
         *
         * @throws MissingSectionException
         */
        @JvmStatic
        public fun fromSpecs(specs: Specs): Pipeline {
            val parser = specs.parser
            val mapper = specs.mapper
            val resp = specs.resp
            if (parser != null && mapper != null && resp != null) return Pipeline(parser, mapper, resp)
            val missing = listOf("parser" to parser, "mapper" to mapper, "resp" to resp).filter { it.second == null }
            throw MissingSectionException(missing.map { it.first })
        }
    }
}

/**
 * The configuration sections that [Pipeline.fromSpecs] needs and the specs
 * lack, named by their configuration keys.
 */
public class MissingSectionException internal constructor(
    sections: List<String>,
) : IllegalArgumentException("configuration has no ${sections.joinToString(", ")} section") {
    public val sections: List<String> = Collections.unmodifiableList(sections.toList())
}
