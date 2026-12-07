plugins {
    id("moldette.published-library")
}

description = "Compiles regular expressions in the syntax of the Rust regex crate to RE2/J patterns"

dependencies {
    api(libs.re2j)
}
