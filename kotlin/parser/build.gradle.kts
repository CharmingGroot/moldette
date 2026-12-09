plugins {
    id("moldette.published-library")
}

description = "Parses one raw record into named text fields"

dependencies {
    api(project(":core"))
    implementation(project(":regex"))
    implementation(libs.jackson.core)
}

// Cases written by the reference implementation; see #197.
tasks.processTestResources {
    from(rootDir.parentFile.resolve("specification/reference-cases")) {
        include("parser.tsv")
        into("reference-cases")
    }
}
