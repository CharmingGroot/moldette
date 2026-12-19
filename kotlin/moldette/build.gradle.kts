plugins {
    id("moldette.published-library")
}

description = "Turns one raw record into one record of a declared output schema"

dependencies {
    api(project(":config"))
    implementation(project(":regex"))
    testImplementation(project(":spec"))
    testImplementation(libs.jackson.core)
}

// Repository files the tests read, so that a change runs them again; see #158.
tasks.named<Test>("test") {
    val repository = rootDir.parentFile
    inputs
        .files(
            repository.resolve("specification/conformance"),
            repository.resolve("examples/reader-rows"),
            repository.resolve("rust/crates/moldette/tests/data"),
            repository.resolve("rust/crates/moldette-config/tests/fixtures"),
            repository.resolve("rust/Cargo.lock"),
        ).withPropertyName("repositoryFiles")
        .withPathSensitivity(PathSensitivity.RELATIVE)
}

// Cases written by the reference implementation; see #197.
tasks.processTestResources {
    from(rootDir.parentFile.resolve("specification/reference-cases")) {
        include("framing.tsv")
        into("reference-cases")
    }
}

// Encoding tables of the encoding_rs version locked in rust/Cargo.lock; see #207.
tasks.processResources {
    from(rootDir.parentFile.resolve("specification/reference-cases/encoding")) {
        include("*.tsv", "encoding_rs.version", "LICENSE-WHATWG")
        into("io/github/charminggroot/moldette/framing")
    }
}
