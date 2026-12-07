plugins {
    id("moldette.published-library")
}

description = "Output formats of moldette responses, such as JSON"

dependencies {
    api(project(":core"))
    implementation(libs.jackson.core)
}
