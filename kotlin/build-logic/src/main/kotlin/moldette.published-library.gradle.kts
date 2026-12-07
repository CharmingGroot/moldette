import com.vanniktech.maven.publish.JavadocJar
import com.vanniktech.maven.publish.KotlinJvm
import com.vanniktech.maven.publish.SourcesJar

plugins {
    id("moldette.kotlin-library")
    id("com.vanniktech.maven.publish")
}

// Published to Maven Central from a kotlin-v* tag; see #158.
mavenPublishing {
    configure(KotlinJvm(javadocJar = JavadocJar.Empty(), sourcesJar = SourcesJar.Sources()))
    coordinates(artifactId = base.archivesName.get())
    publishToMavenCentral()
    signAllPublications()
    pom {
        name = base.archivesName
        description = provider { project.description }
        url = "https://github.com/CharmingGroot/moldette"
        inceptionYear = "2026"
        licenses {
            license {
                name = "Apache-2.0"
                url = "https://www.apache.org/licenses/LICENSE-2.0.txt"
                distribution = "repo"
            }
        }
        developers {
            developer {
                id = "CharmingGroot"
                name = "Ho Geun Choi"
                url = "https://github.com/CharmingGroot"
            }
        }
        scm {
            url = "https://github.com/CharmingGroot/moldette"
            connection = "scm:git:https://github.com/CharmingGroot/moldette.git"
            developerConnection = "scm:git:ssh://git@github.com/CharmingGroot/moldette.git"
        }
    }
}
