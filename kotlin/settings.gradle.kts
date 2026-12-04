pluginManagement {
    includeBuild("build-logic")
}

dependencyResolutionManagement {
    repositoriesMode = RepositoriesMode.FAIL_ON_PROJECT_REPOS
    repositories {
        mavenCentral()
    }
}

rootProject.name = "moldette"

include(":core", ":regex", ":parser", ":mapper", ":resp", ":config", ":spec", ":moldette")
