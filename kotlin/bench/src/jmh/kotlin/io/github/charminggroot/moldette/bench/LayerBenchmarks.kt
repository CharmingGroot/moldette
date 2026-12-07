package io.github.charminggroot.moldette.bench

import io.github.charminggroot.moldette.Pipeline
import io.github.charminggroot.moldette.core.FieldRecord
import io.github.charminggroot.moldette.core.Mapped
import io.github.charminggroot.moldette.mapper.MapperSpec
import io.github.charminggroot.moldette.parser.ParserSpec
import io.github.charminggroot.moldette.resp.RespSpec
import org.openjdk.jmh.annotations.Benchmark
import org.openjdk.jmh.annotations.Level
import org.openjdk.jmh.annotations.Param
import org.openjdk.jmh.annotations.Scope
import org.openjdk.jmh.annotations.Setup
import org.openjdk.jmh.annotations.State
import org.openjdk.jmh.annotations.TearDown
import org.openjdk.jmh.infra.Blackhole

// One operation runs every input of a case, as one iteration of the Rust
// benchmarks does; see #64.

@State(Scope.Benchmark)
public open class ParserBench {
    @JvmField
    @Param("regex", "delimited", "json", "kv")
    public var format: String = ""

    @JvmField
    @Param("record/100B", "record/10KiB", "record/1MiB", "batch/1MiB", "batch/16MiB")
    public var case: String = ""

    private lateinit var spec: ParserSpec
    private lateinit var inputs: List<String>

    @Setup(Level.Trial)
    public fun setUp() {
        val workload = workload(format)
        spec = parserSpec(workload)
        inputs = case(workload, case, workload::raw).inputs
    }

    @Benchmark
    public fun parse(blackhole: Blackhole) {
        for (raw in inputs) blackhole.consume(spec.parse(raw))
    }
}

@State(Scope.Benchmark)
public open class ParserThreadsBench {
    @JvmField
    @Param("regex", "delimited", "json", "kv")
    public var format: String = ""

    @JvmField
    @Param("1", "2", "4", "8")
    public var threads: Int = 0

    private lateinit var spec: ParserSpec
    private lateinit var inputs: List<String>
    private lateinit var workers: Workers

    @Setup(Level.Trial)
    public fun setUp() {
        val workload = workload(format)
        spec = parserSpec(workload)
        inputs = case(workload, "batch/1MiB", workload::raw).inputs
        workers = Workers(threads)
    }

    @TearDown(Level.Trial)
    public fun tearDown() {
        workers.close()
    }

    @Benchmark
    public fun parse(blackhole: Blackhole) {
        workers.run { for (raw in inputs) blackhole.consume(spec.parse(raw)) }
    }
}

@State(Scope.Benchmark)
public open class MapperBench {
    @JvmField
    @Param("regex", "delimited", "json", "kv")
    public var format: String = ""

    @JvmField
    @Param("record/100B", "record/10KiB", "record/1MiB", "batch/1MiB", "batch/16MiB")
    public var case: String = ""

    private lateinit var spec: MapperSpec
    private lateinit var inputs: List<FieldRecord>

    @Setup(Level.Trial)
    public fun setUp() {
        val workload = workload(format)
        spec = mapperSpec(workload)
        inputs = case(workload, case, workload::fields).inputs
    }

    @Benchmark
    public fun map(blackhole: Blackhole) {
        for (record in inputs) blackhole.consume(spec.map(record))
    }
}

@State(Scope.Benchmark)
public open class MapperThreadsBench {
    @JvmField
    @Param("regex", "delimited", "json", "kv")
    public var format: String = ""

    @JvmField
    @Param("1", "2", "4", "8")
    public var threads: Int = 0

    private lateinit var spec: MapperSpec
    private lateinit var inputs: List<FieldRecord>
    private lateinit var workers: Workers

    @Setup(Level.Trial)
    public fun setUp() {
        val workload = workload(format)
        spec = mapperSpec(workload)
        inputs = case(workload, "batch/1MiB", workload::fields).inputs
        workers = Workers(threads)
    }

    @TearDown(Level.Trial)
    public fun tearDown() {
        workers.close()
    }

    @Benchmark
    public fun map(blackhole: Blackhole) {
        workers.run { for (record in inputs) blackhole.consume(spec.map(record)) }
    }
}

@State(Scope.Benchmark)
public open class RespBench {
    @JvmField
    @Param("regex", "delimited", "json", "kv")
    public var format: String = ""

    @JvmField
    @Param("record/100B", "record/10KiB", "record/1MiB", "batch/1MiB", "batch/16MiB")
    public var case: String = ""

    private lateinit var spec: RespSpec
    private lateinit var inputs: List<Mapped>

    @Setup(Level.Trial)
    public fun setUp() {
        val workload = workload(format)
        spec = respSpec(workload)
        inputs = case(workload, case, workload::mapped).inputs
    }

    @Benchmark
    public fun respond(blackhole: Blackhole) {
        if (case.startsWith("batch/")) {
            blackhole.consume(spec.respondBatch(inputs))
        } else {
            for (mapped in inputs) blackhole.consume(spec.respond(mapped))
        }
    }
}

@State(Scope.Benchmark)
public open class RespThreadsBench {
    @JvmField
    @Param("regex", "delimited", "json", "kv")
    public var format: String = ""

    @JvmField
    @Param("1", "2", "4", "8")
    public var threads: Int = 0

    private lateinit var spec: RespSpec
    private lateinit var inputs: List<Mapped>
    private lateinit var workers: Workers

    @Setup(Level.Trial)
    public fun setUp() {
        val workload = workload(format)
        spec = respSpec(workload)
        inputs = case(workload, "batch/1MiB", workload::mapped).inputs
        workers = Workers(threads)
    }

    @TearDown(Level.Trial)
    public fun tearDown() {
        workers.close()
    }

    @Benchmark
    public fun respond(blackhole: Blackhole) {
        workers.run { for (mapped in inputs) blackhole.consume(spec.respond(mapped)) }
    }
}

@State(Scope.Benchmark)
public open class PipelineBench {
    @JvmField
    @Param("regex", "delimited", "json", "kv")
    public var format: String = ""

    @JvmField
    @Param("record/100B", "record/10KiB", "record/1MiB", "batch/1MiB", "batch/16MiB")
    public var case: String = ""

    private lateinit var pipeline: Pipeline
    private lateinit var inputs: List<String>

    @Setup(Level.Trial)
    public fun setUp() {
        val workload = workload(format)
        pipeline = pipeline(workload)
        inputs = case(workload, case, workload::raw).inputs
    }

    @Benchmark
    public fun process(blackhole: Blackhole) {
        if (case.startsWith("batch/")) {
            blackhole.consume(pipeline.processBatch(inputs))
        } else {
            for (raw in inputs) blackhole.consume(pipeline.process(raw))
        }
    }
}

@State(Scope.Benchmark)
public open class PipelineThreadsBench {
    @JvmField
    @Param("regex", "delimited", "json", "kv")
    public var format: String = ""

    @JvmField
    @Param("1", "2", "4", "8")
    public var threads: Int = 0

    private lateinit var pipeline: Pipeline
    private lateinit var inputs: List<String>
    private lateinit var workers: Workers

    @Setup(Level.Trial)
    public fun setUp() {
        val workload = workload(format)
        pipeline = pipeline(workload)
        inputs = case(workload, "batch/1MiB", workload::raw).inputs
        workers = Workers(threads)
    }

    @TearDown(Level.Trial)
    public fun tearDown() {
        workers.close()
    }

    @Benchmark
    public fun process(blackhole: Blackhole) {
        workers.run { for (raw in inputs) blackhole.consume(pipeline.process(raw)) }
    }
}
