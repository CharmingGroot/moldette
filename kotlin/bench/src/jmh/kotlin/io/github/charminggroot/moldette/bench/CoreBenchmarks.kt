package io.github.charminggroot.moldette.bench

import io.github.charminggroot.moldette.core.FieldRecord
import io.github.charminggroot.moldette.core.Mapped
import io.github.charminggroot.moldette.core.OutputSchema
import io.github.charminggroot.moldette.core.Value
import org.openjdk.jmh.annotations.Benchmark
import org.openjdk.jmh.annotations.Level
import org.openjdk.jmh.annotations.Param
import org.openjdk.jmh.annotations.Scope
import org.openjdk.jmh.annotations.Setup
import org.openjdk.jmh.annotations.State
import org.openjdk.jmh.infra.Blackhole

// The core benchmarks of rust/benches/core, without `value/into_owned`,
// which copies a borrowed text and has no Kotlin counterpart.

@State(Scope.Benchmark)
public open class CoreBench {
    @JvmField
    @Param("8", "64", "512")
    public var width: Int = 0

    private lateinit var names: List<String>
    private lateinit var schema: OutputSchema

    @Setup(Level.Trial)
    public fun setUp() {
        names = fieldNames(width)
        schema = wideSchema(width)
    }

    @Benchmark
    public fun fieldRecordInsertGet(blackhole: Blackhole) {
        val record = FieldRecord()
        for (name in names) record.insert(name, name)
        for (name in names) blackhole.consume(record.get(name))
    }

    @Benchmark
    public fun mappedInsertGet(blackhole: Blackhole) {
        val mapped = Mapped()
        for (name in names) mapped.insert(name, Value.Str(name))
        for (name in names) blackhole.consume(mapped.get(name))
    }

    @Benchmark
    public fun schemaField(blackhole: Blackhole) {
        for (name in names) blackhole.consume(schema.field(name))
    }
}
