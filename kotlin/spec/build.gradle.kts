plugins {
    id("moldette.kotlin-library")
}

dependencies {
    api(project(":core"))
    implementation(libs.jackson.core)
}
