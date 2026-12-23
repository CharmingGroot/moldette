"""Writes a zip of the Maven repository files a build needs to use moldette
without access to Maven Central.

Usage: offline_bundle.py VERSION OUTPUT

A throwaway Gradle build with an empty Gradle home resolves the compile and
runtime classpaths of `io.github.charminggroot:moldette:VERSION` and
`moldette-spec`, the one module the facade does not depend on, from Maven
Central. Every file Gradle downloaded, parent POMs and BOMs included, is laid
out as a Maven repository under `repository/`, checked against the SHA-1 Maven
Central publishes, and joined by its `.asc` signature where Maven Central has
one, and by the sources jars of the moldette modules. `SHA256SUMS` lists every
file. A second build that may read only the bundle resolves the same
classpaths before the zip is written.

Run it from any directory with a JDK for Gradle, once VERSION is on Maven
Central. The Gradle distribution of the wrapper is reused when it is already
downloaded.
"""

import hashlib
import os
import pathlib
import shutil
import subprocess
import sys
import tempfile
import urllib.error
import urllib.request
import zipfile

CENTRAL = "https://repo1.maven.org/maven2"
GROUP = "io.github.charminggroot"
KOTLIN = pathlib.Path(__file__).resolve().parent

BUILD = """
plugins {
    `java-library`
}

dependencies {
    implementation("%s:moldette:%s")
    implementation("%s:moldette-spec:%s")
}

val classpaths = listOf(configurations.compileClasspath, configurations.runtimeClasspath)

tasks.register("resolve") {
    doLast {
        classpaths.flatMap { it.get().files }.map { it.name }.toSortedSet().forEach { println(it) }
    }
}
"""


def gradle(project, repository, home, version):
    (project / "settings.gradle.kts").write_text(
        "dependencyResolutionManagement {\n"
        f"    repositories {{\n        {repository}\n    }}\n"
        "}\n"
        'rootProject.name = "offline-bundle"\n'
    )
    (project / "build.gradle.kts").write_text(BUILD % (GROUP, version, GROUP, version))
    dists = pathlib.Path(os.environ.get("GRADLE_USER_HOME", pathlib.Path.home() / ".gradle")) / "wrapper"
    if dists.is_dir() and not (home / "wrapper").exists():
        home.mkdir(parents=True, exist_ok=True)
        (home / "wrapper").symlink_to(dists)
    command = [str(KOTLIN / "gradlew"), "-p", str(project), "-g", str(home)]
    try:
        result = subprocess.run(
            [*command, "--no-configuration-cache", "-q", "resolve"],
            check=True,
            capture_output=True,
            text=True,
        )
    finally:
        # The daemon writes to `home`, which is deleted at the end.
        subprocess.run([*command, "--stop"], capture_output=True)
    return sorted(line for line in result.stdout.splitlines() if line)


def fetch(url):
    try:
        with urllib.request.urlopen(url, timeout=60) as response:
            return response.read()
    except urllib.error.HTTPError as error:
        if error.code == 404:
            return None
        raise


def collect(home, repository):
    """Lays out the files of the Gradle cache as a Maven repository."""
    cache = home / "caches" / "modules-2" / "files-2.1"
    files = []
    for path in sorted(cache.glob("*/*/*/*/*")):
        group, module, version = path.parts[-5:-2]
        relative = pathlib.Path(*group.split("."), module, version, path.name)
        sha1 = fetch(f"{CENTRAL}/{relative.as_posix()}.sha1")
        actual = hashlib.sha1(path.read_bytes()).hexdigest()
        if sha1 is None or sha1.decode().split()[0] != actual:
            raise SystemExit(f"{relative} does not match the SHA-1 of Maven Central")
        target = repository / relative
        target.parent.mkdir(parents=True, exist_ok=True)
        shutil.copyfile(path, target)
        files.append(relative)
    return files


def main(version, output):
    output = pathlib.Path(output).resolve()
    with tempfile.TemporaryDirectory() as temporary:
        work = pathlib.Path(temporary)
        repository = work / "bundle" / "repository"
        (work / "online").mkdir()
        (work / "offline").mkdir()
        expected = gradle(work / "online", "mavenCentral()", work / "online-home", version)
        files = collect(work / "online-home", repository)

        for relative in list(files):
            if relative.parts[: len(GROUP.split("."))] == tuple(GROUP.split(".")) and relative.suffix == ".pom":
                sources = relative.with_name(relative.stem + "-sources.jar")
                content = fetch(f"{CENTRAL}/{sources.as_posix()}")
                if content is not None:
                    (repository / sources).write_bytes(content)
                    files.append(sources)
        for relative in list(files):
            signature = fetch(f"{CENTRAL}/{relative.as_posix()}.asc")
            if signature is not None:
                (repository / f"{relative}.asc").write_bytes(signature)
                files.append(pathlib.Path(f"{relative}.asc"))

        offline = gradle(work / "offline", f'maven {{ url = uri("{repository.as_uri()}") }}', work / "offline-home", version)
        if offline != expected:
            raise SystemExit(f"the bundle resolves {offline}, Maven Central {expected}")

        sums = sorted(
            f"{hashlib.sha256((repository / relative).read_bytes()).hexdigest()}  repository/{relative.as_posix()}"
            for relative in files
        )
        (work / "bundle" / "SHA256SUMS").write_text("\n".join(sums) + "\n")
        with zipfile.ZipFile(output, "w", zipfile.ZIP_DEFLATED) as archive:
            for path in sorted((work / "bundle").rglob("*")):
                if path.is_file():
                    archive.write(path, path.relative_to(work / "bundle").as_posix())
        print("\n".join(expected))
        print(f"{output}: {len(files)} files")


if __name__ == "__main__":
    if len(sys.argv) != 3:
        raise SystemExit(__doc__)
    main(sys.argv[1], sys.argv[2])
