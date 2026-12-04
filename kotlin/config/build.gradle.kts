plugins {
    id("moldette.kotlin-library")
}

dependencies {
    api(project(":core"))
    api(project(":parser"))
    api(project(":mapper"))
    api(project(":resp"))
}
