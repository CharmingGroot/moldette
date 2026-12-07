plugins {
    id("moldette.kotlin-library")
    alias(libs.plugins.jmh)
}

// Benchmarks of the Kotlin modules on the workloads of rust/benches; see #64.
// Not published, and not run in CI, where shared runners vary.

dependencies {
    implementation(project(":moldette"))
}

jmh {
    jmhVersion = libs.versions.jmh
    fork = 1
    warmupIterations = 3
    warmup = "1s"
    iterations = 3
    timeOnIteration = "1s"
    benchmarkMode = listOf("sample")
    timeUnit = "ms"
    resultFormat = "JSON"
    jvmArgsAppend = listOf("-Dmoldette.repository=${rootDir.parentFile}")
}

tasks.named("check") {
    dependsOn("jmhClasses")
}

tasks.named<Test>("test") {
    val repository = rootDir.parentFile
    inputs
        .files(repository.resolve("rust/crates/moldette-config/tests/fixtures"), repository.resolve("rust/benches/support/data"))
        .withPropertyName("repositoryFiles")
        .withPathSensitivity(PathSensitivity.RELATIVE)
}
