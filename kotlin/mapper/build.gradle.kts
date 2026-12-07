plugins {
    id("moldette.published-library")
}

description = "Maps parsed fields onto a declared output schema"

dependencies {
    api(project(":core"))
    implementation(project(":regex"))
}
