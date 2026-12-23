pluginManagement {
    repositories {
        google()
        // Google's mirror of Maven Central first: Central rate-limits GitHub's runners (HTTP 429),
        // and Gradle fails on a 429 instead of trying the next repository.
        maven("https://maven-central.storage-download.googleapis.com/maven2/")
        mavenCentral()
        gradlePluginPortal()
    }
}
dependencyResolutionManagement {
    repositories {
        google()
        // Google's mirror of Maven Central first: Central rate-limits GitHub's runners (HTTP 429),
        // and Gradle fails on a 429 instead of trying the next repository.
        maven("https://maven-central.storage-download.googleapis.com/maven2/")
        mavenCentral()
        maven { url = uri("$rootDir/sheen"); content { includeGroup("dev.sheen") } }
    }
}
rootProject.name = "lagless"
include(":app")
