// Swiftly for Android.
pluginManagement {
    repositories {
        google {
            content {
                includeGroupByRegex("com\\.android.*")
                includeGroupByRegex("com\\.google.*")
                includeGroupByRegex("androidx.*")
            }
        }
        mavenCentral()
        gradlePluginPortal()
    }
}
dependencyResolutionManagement {
    repositoriesMode.set(RepositoriesMode.FAIL_ON_PROJECT_REPOS)
    repositories {
        google()
        mavenCentral()
    }
}
rootProject.name = "Swiftly"
if (file("ffmpeg/build.gradle.kts").isFile) include(":ffmpeg")
// The public source of Swiftly Music carries only what Music needs of the Player's modules, not the modules.
if (file("phone/build.gradle.kts").isFile) include(":phone")
include(":shared")
include(":design")
if (file("rustcore/build.gradle.kts").isFile) include(":rustcore")
// The Music app and its sound output. Only with `-Pswiftly.music`: a player build neither configures nor compiles them.
if (providers.gradleProperty("swiftly.music").isPresent) include(":music-audio", ":music")
