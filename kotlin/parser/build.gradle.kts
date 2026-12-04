plugins {
    id("moldette.kotlin-library")
}

dependencies {
    api(project(":core"))
    implementation(project(":regex"))
    implementation(libs.jackson.core)
}
