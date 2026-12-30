// Sound output and system controls of the Music app on Android phones, tablets and TV. The player app does not use it.
// Part of the build only with `-Pswiftly.music` (settings.gradle.kts), because it compiles against the Kotlin bindings of the
// music core (build/android-core/music/kotlin), which a player build does not make.
plugins {
    alias(libs.plugins.android.library)
}

val coreOut = rootProject.layout.projectDirectory.dir("../build/android-core/music")

android {
    namespace = "de.paulherter.swiftly.music.audio"
    compileSdk { version = release(37) { minorApiLevel = 1 } }
    defaultConfig { minSdk = 28 }
    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }
    sourceSets {
        getByName("main") {
            // `src/core`: the few lines that know the generated bindings.
            kotlin.srcDir("src/core/kotlin")
            kotlin.srcDir(coreOut.dir("kotlin"))
            jniLibs.srcDir(coreOut.dir("jniLibs"))
        }
    }
    testOptions { unitTests.isReturnDefaultValues = true }
}

dependencies {
    // The same version as :rustcore, see the reasons there.
    api("net.java.dev.jna:jna:5.19.1@aar")
    implementation("androidx.annotation:annotation:1.9.1")
    implementation(libs.androidx.core.ktx)
    implementation(libs.kotlinx.coroutines.android)
    testImplementation("junit:junit:4.13.2")
}
