package io.github.charminggroot.moldette.bench

import io.github.charminggroot.moldette.config.Config
import io.github.charminggroot.moldette.config.Registry
import org.openjdk.jmh.annotations.Benchmark
import org.openjdk.jmh.annotations.Level
import org.openjdk.jmh.annotations.Param
import org.openjdk.jmh.annotations.Scope
import org.openjdk.jmh.annotations.Setup
import org.openjdk.jmh.annotations.State

@State(Scope.Benchmark)
public open class ConfigBench {
    @JvmField
    @Param("regex", "delimited", "json", "kv", "wide/10KiB", "wide/1MiB")
    public var text: String = ""

    private lateinit var yaml: String
    private lateinit var config: Config
    private val registry = Registry()

    @Setup(Level.Trial)
    public fun setUp() {
        yaml = configTexts().first { it.name == text }.yaml
        config = Config.fromYaml(yaml)
    }

    @Benchmark
    public fun fromYaml(): Config = Config.fromYaml(yaml)

    @Benchmark
    public fun build(): Any = config.build(registry)

    @Benchmark
    public fun check(): Any = config.check()
}

@State(Scope.Benchmark)
public open class ConfigJsonBench {
    @JvmField
    @Param("wide/10KiB", "wide/1MiB")
    public var text: String = ""

    private lateinit var json: String

    @Setup(Level.Trial)
    public fun setUp() {
        json = configTexts().first { it.name == text }.json!!
    }

    @Benchmark
    public fun fromJson(): Config = Config.fromJson(json)
}
