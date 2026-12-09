plugins {
    id("moldette.published-library")
}

description = "Output formats of moldette responses, such as JSON"

dependencies {
    api(project(":core"))
    implementation(libs.jackson.core)
}

// Cases written by the reference implementation; see #197.
tasks.processTestResources {
    from(rootDir.parentFile.resolve("specification/reference-cases")) {
        include("spec.tsv")
        into("reference-cases")
    }
}
