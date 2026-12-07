plugins {
    id("moldette.published-library")
}

description = "Parses one raw record into named text fields"

dependencies {
    api(project(":core"))
    implementation(project(":regex"))
    implementation(libs.jackson.core)
}
