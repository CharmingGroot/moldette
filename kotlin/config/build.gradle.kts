plugins {
    id("moldette.published-library")
}

description = "Builds moldette layer specs from configuration files written in YAML or JSON"

dependencies {
    api(project(":core"))
    api(project(":parser"))
    api(project(":mapper"))
    api(project(":resp"))
    implementation(project(":regex"))
    implementation(libs.jackson.core)
    implementation(libs.snakeyaml.engine)
    testImplementation(project(":spec"))
}

// Repository files the tests read, so that a change runs them again; see #158.
tasks.named<Test>("test") {
    val repository = rootDir.parentFile
    inputs
        .files(
            repository.resolve("docs"),
            repository.resolve("README.md"),
            repository.resolve("README.ko.md"),
            repository.resolve("plugins/moldette/skills/moldette/SKILL.md"),
            repository.resolve("rust/crates/moldette-config/tests/fixtures"),
        ).withPropertyName("repositoryFiles")
        .withPathSensitivity(PathSensitivity.RELATIVE)
}

// Cases written by the reference implementation; see #197.
tasks.processTestResources {
    from(rootDir.parentFile.resolve("specification/reference-cases")) {
        include("config.tsv")
        into("reference-cases")
    }
}
