plugins {
    id("moldette.published-library")
}

description = "Compiles regular expressions in the syntax of the Rust regex crate to RE2/J patterns"

dependencies {
    api(libs.re2j)
}

// The lockfile the tables are checked against, so that a change runs the tests again; see #158.
tasks.named<Test>("test") {
    inputs
        .file(rootDir.parentFile.resolve("rust/Cargo.lock"))
        .withPropertyName("cargoLock")
        .withPathSensitivity(PathSensitivity.RELATIVE)
}
