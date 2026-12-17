plugins {
    id("moldette.published-library")
}

description = "Compiles regular expressions in the syntax of the Rust regex crate to RE2/J patterns"

dependencies {
    api(project(":core"))
    api(libs.re2j)
}

// The lockfile the tables are checked against, so that a change runs the tests again; see #158.
tasks.named<Test>("test") {
    inputs
        .file(rootDir.parentFile.resolve("rust/Cargo.lock"))
        .withPropertyName("cargoLock")
        .withPathSensitivity(PathSensitivity.RELATIVE)
}

// Cases written by the reference implementation; see #197.
tasks.processTestResources {
    from(rootDir.parentFile.resolve("specification/reference-cases")) {
        include("regex.tsv", "backtrack.tsv")
        into("reference-cases")
    }
}

// Unicode tables of the regex-syntax version locked in rust/Cargo.lock; see #197.
tasks.processResources {
    from(rootDir.parentFile.resolve("specification/reference-cases/unicode")) {
        include("unicode.bin", "regex-syntax.version", "LICENSE-UNICODE")
        into("io/github/charminggroot/moldette/regex")
    }
}
