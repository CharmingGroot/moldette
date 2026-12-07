plugins {
    id("moldette.published-library")
}

description = "Turns mapped records into moldette responses"

dependencies {
    api(project(":core"))
}
