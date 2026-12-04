import org.gradle.api.artifacts.component.ModuleComponentIdentifier
import org.gradle.api.artifacts.result.ResolvedComponentResult
import org.gradle.api.artifacts.result.ResolvedDependencyResult
import org.jetbrains.kotlin.gradle.dsl.JvmTarget

plugins {
    `java-library`
    kotlin("jvm")
}

java {
    toolchain {
        languageVersion = JavaLanguageVersion.of(21)
    }
}

// Built with JDK 21 for Java 17; see #158.
kotlin {
    explicitApi()
    compilerOptions {
        jvmTarget = JvmTarget.JVM_17
        freeCompilerArgs.add("-Xjdk-release=17")
        allWarningsAsErrors = true
    }
}

tasks.withType<JavaCompile>().configureEach {
    options.release = 17
}

val libs = versionCatalogs.named("libs")

dependencies {
    "testImplementation"(platform(libs.findLibrary("junit-bom").get()))
    "testImplementation"(kotlin("test"))
    "testRuntimeOnly"("org.junit.platform:junit-platform-launcher")
}

tasks.withType<Test>().configureEach {
    useJUnitPlatform()
}

base {
    archivesName = if (project.name == "moldette") "moldette" else "moldette-${project.name}"
}

// Runtime dependencies are reviewed with their licenses before they are
// added, as cargo-deny does for the crates; see #158.
val allowedRuntimeDependencies =
    mapOf(
        "org.jetbrains.kotlin:kotlin-stdlib" to "Apache-2.0",
        "org.jetbrains:annotations" to "Apache-2.0",
        "com.google.re2j:re2j" to "BSD-3-Clause",
        "com.fasterxml.jackson.core:jackson-core" to "Apache-2.0",
        // The version platform jackson-core declares; it holds no code.
        "com.fasterxml.jackson:jackson-bom" to "Apache-2.0",
        "org.jspecify:jspecify" to "Apache-2.0",
        "org.snakeyaml:snakeyaml-engine" to "Apache-2.0",
    )

val runtimeGraph =
    configurations.named("runtimeClasspath").flatMap { it.incoming.resolutionResult.rootComponent }

val checkRuntimeDependencies =
    tasks.register("checkRuntimeDependencies") {
        description = "Fails on a runtime dependency that is not in the reviewed list."
        val root = runtimeGraph
        val allowed = allowedRuntimeDependencies.keys
        doLast {
            val modules = sortedSetOf<String>()
            val visited = HashSet<String>()
            val pending = ArrayDeque<ResolvedComponentResult>(listOf(root.get()))
            while (pending.isNotEmpty()) {
                val component = pending.removeFirst()
                if (!visited.add(component.id.displayName)) continue
                (component.id as? ModuleComponentIdentifier)?.let { modules.add("${it.group}:${it.module}") }
                component.dependencies.filterIsInstance<ResolvedDependencyResult>().forEach { pending.add(it.selected) }
            }
            val unknown = modules - allowed
            check(unknown.isEmpty()) { "runtime dependencies not reviewed: ${unknown.joinToString()}" }
        }
    }

tasks.named("check") {
    dependsOn(checkRuntimeDependencies)
}

