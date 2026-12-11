plugins {
    id("moldette.published-library")
}

description = "Maps parsed fields onto a declared output schema"

dependencies {
    api(project(":core"))
    implementation(project(":regex"))
}

// Case mappings of the Unicode Character Database; see #209.
tasks.processResources {
    from(rootDir.parentFile.resolve("specification/reference-cases/unicode")) {
        include("case.tsv", "LICENSE-UNICODE")
        into("io/github/charminggroot/moldette/mapper")
    }
}

// Cases written by the reference implementation; see #197.
tasks.processTestResources {
    from(rootDir.parentFile.resolve("specification/reference-cases")) {
        include("mapper.tsv")
        include("timestamp.tsv")
        into("reference-cases")
    }
}
