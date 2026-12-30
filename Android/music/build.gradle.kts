// Swiftly Music for Android phones and tablets. Mirrors Sources/Music/iOS + Sources/Music/Shared; the parts, tokens and texts are the
// player's own modules (:design, :shared). Part of the build only with `-Pswiftly.music` (settings.gradle.kts).
plugins {
    alias(libs.plugins.android.application)
    alias(libs.plugins.kotlin.compose)
}

// Signed with the player's upload key, read as in :phone: the key lies outside all repos, its password in the macOS keychain, asked for only by
// a release build. Without them (the Linux build machine) the package comes out unsigned and is signed on the Mac.
val uploadKey = file(System.getProperty("user.home") + "/.swiftly-android/swiftly-upload.jks")
val releaseBuild = gradle.startParameter.taskNames.any { it.contains("Release", ignoreCase = true) }
val signingPassword: String? = if (releaseBuild && uploadKey.exists()) runCatching {
    providers.exec { commandLine("security", "find-generic-password", "-s", "swiftly-android-signatur", "-w") }
        .standardOutput.asText.get().trim().ifEmpty { null }
}.getOrNull() else null

/** `MARKETING_VERSION` and `CURRENT_PROJECT_VERSION` of the iPhone's Music app: one version for every platform. */
fun appleSetting(name: String): String =
    Regex("""^\s*$name:\s*"?([\d.]+)"?""", RegexOption.MULTILINE).find(file("../../project-music.yml").readText())?.groupValues?.get(1)
        ?: error("$name is missing in project-music.yml")

// **Where a build is sold** (the player's flavours; flavours here would rename Music's tasks and packages). `play`: with Google Play Billing, for the
// bundle that goes to Play. `direct`: sells nothing, without the library and its BILLING permission. A bundle is `play`, every other build `direct`;
// `-Pswiftly.music.store=play` or `=direct` says so itself. The code of each lies in `src/play` and `src/direct`.
val store = findProperty("swiftly.music.store")?.toString() ?: if (gradle.startParameter.taskNames.any { it.contains("bundle", ignoreCase = true) }) "play" else "direct"
require(store == "play" || store == "direct") { "swiftly.music.store is play or direct, not $store" }

val vorschau = findProperty("vorschau") == "true"

android {
    namespace = "de.paulherter.swiftly.music"
    compileSdk { version = release(37) { minorApiLevel = 1 } }
    defaultConfig {
        applicationId = "de.paulherter.swiftly.music"
        // **Preview build for a test phone** (`-Pvorschau=true`, as in :phone): own applicationId and label, so it installs next to
        // the store's version and never touches its sign-in or downloads. Release code, signed with the debug key, never uploaded.
        if (vorschau) applicationIdSuffix = ".vorschau"
        manifestPlaceholders["appLabel"] = if (vorschau) "Music Vorschau" else "Swiftly Music"
        minSdk = 28
        targetSdk = 36
        versionCode = appleSetting("CURRENT_PROJECT_VERSION").toInt()
        versionName = appleSetting("MARKETING_VERSION")
        // The ABIs the music core is built for (Werkzeuge/android-build-linux.sh <step> music).
        ndk { abiFilters += findProperty("onlyAbi")?.toString()?.split(",") ?: listOf("arm64-v8a", "armeabi-v7a", "x86_64") }
    }
    signingConfigs {
        if (signingPassword != null) create("play") {
            storeFile = uploadKey
            storePassword = signingPassword
            keyAlias = "swiftly-upload"
            keyPassword = signingPassword
        }
    }
    buildTypes {
        getByName("release") {
            if (vorschau) signingConfig = signingConfigs.getByName("debug")
            else if (signingPassword != null) signingConfig = signingConfigs.getByName("play")
            // `-PnoR8=true` turns R8 off for a comparison, as in :phone.
            val r8 = findProperty("noR8") != "true"
            isMinifyEnabled = r8
            isShrinkResources = r8
            proguardFiles(getDefaultProguardFile("proguard-android-optimize.txt"), "proguard-rules.pro")
        }
    }
    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }
    buildFeatures { compose = true; buildConfig = true }
    testOptions {
        // Compose UI checks on the JVM (Robolectric), as in :phone.
        unitTests.isIncludeAndroidResources = true
        unitTests.all { it.systemProperty("user.language", "en"); it.systemProperty("user.country", "US"); it.systemProperty("user.timezone", "UTC") }
    }
    packaging { jniLibs { useLegacyPackaging = false } }
}

/**
 * The host services the player already has (HTTP, sealed secrets, plain storage), against the bindings of the music core. Both cores
 * share the Rust interfaces behind them, only the package of the generated Kotlin differs, so the one source stays in :rustcore.
 */
abstract class MusicHosts : DefaultTask() {
    @get:InputFiles abstract val sources: ConfigurableFileCollection
    @get:OutputDirectory abstract val out: DirectoryProperty

    @TaskAction
    fun write() {
        val dir = out.get().asFile.apply { deleteRecursively(); mkdirs() }
        for (file in sources) {
            var text = file.readText()
            if (file.name == "AndroidStores.kt") {
                // The rest of the file serves interfaces only the player's core has.
                val end = text.indexOf("/** Where the core keeps disposable files")
                check(end > 0) { "AndroidStores.kt no longer has the mark the music hosts end at" }
                text = text.substring(0, end).lineSequence()
                    .filterNot { it.endsWith("rustcore.LanguageNames") || it.endsWith("rustcore.Platform") }.joinToString("\n")
            }
            text = text.replace("de.paulherter.swiftly.rustcore.host", "de.paulherter.swiftly.music.host")
                .replace("de.paulherter.swiftly.rustcore.", "de.paulherter.swiftly.music.core.")
            dir.resolve(file.name).writeText(text)
        }
    }
}

/** The player's network rules, backup rules, theme and brand marks: one file each, for both apps. */
abstract class PlayerResources : DefaultTask() {
    @get:Internal abstract val root: DirectoryProperty
    @get:Input abstract val names: ListProperty<String>
    @get:InputFiles abstract val files: ConfigurableFileCollection
    @get:OutputDirectory abstract val out: DirectoryProperty

    @TaskAction
    fun write() {
        val dir = out.get().asFile.apply { deleteRecursively(); mkdirs() }
        for (name in names.get()) root.get().file(name).asFile.copyTo(dir.resolve(name))
    }
}

androidComponents {
    onVariants { variant ->
        val name = variant.name.replaceFirstChar { it.uppercase() }
        val hosts = tasks.register<MusicHosts>("musicHosts$name") {
            val dir = rootProject.layout.projectDirectory.dir("rustcore/src/main/kotlin/de/paulherter/swiftly/rustcore/host")
            sources.from(dir.file("AndroidHttpClient.kt"), dir.file("AndroidStores.kt"))
        }
        val resources = tasks.register<PlayerResources>("playerResources$name") {
            val dir = rootProject.layout.projectDirectory.dir("phone/src/main/res")
            val list = listOf("xml/network_trust.xml", "xml/no_backup.xml", "values/themes.xml", "values/tokens_launch.xml",
                              "drawable/brand_jellyfin.xml", "drawable-nodpi/brand_engine.xml")
            root.set(dir)
            names.set(list)
            files.from(list.map { dir.file(it) })
        }
        variant.sources.kotlin?.addGeneratedSourceDirectory(hosts, MusicHosts::out)
        variant.sources.kotlin?.addStaticSourceDirectory("src/$store/java")
        variant.sources.kotlin?.addStaticSourceDirectory(if (findProperty("share") == "true") "src/share/java" else "src/noshare/java")
        variant.sources.res?.addGeneratedSourceDirectory(resources, PlayerResources::out)
    }
}

// **Connecting devices is a switch, off** (`-Pshare=true`, with a core built by `SHARE=1 Werkzeuge/android-build-linux.sh <step> music`), as in :phone:
// without it only the empty names of `src/noshare` are compiled.
val share = findProperty("share") == "true"
if (share) {
    // The player's own table of these texts (`Texts.kt` reads every `<lang>.*.json`).
    android.sourceSets.getByName("main").assets.srcDir("../phone/src/share/assets")
    // What only the packages straight from us say.
    if (store == "direct") android.sourceSets.getByName("main").assets.srcDir("../phone/src/shareDirect/assets")
    // The link in the QR code opens the app (`ShareLinkActivity`).
    androidComponents.onVariants { it.sources.manifests.addStaticManifestFile("src/share/AndroidManifest.xml") }
}

// **The licence texts live once in the repo** (`LICENSES/`), as in :phone; the TV's page "Open-Source-Lizenzen" reads them.
val copyLicenses by tasks.registering(Copy::class) {
    from(rootProject.file("../LICENSES"))
    into(layout.buildDirectory.dir("generated/licenses/licenses"))
}
android.sourceSets.getByName("main").assets.srcDir(file("build/generated/licenses"))
tasks.named("preBuild") { dependsOn(copyLicenses) }

dependencies {
    // The music core, its bindings and the sound output.
    implementation(project(":music-audio"))
    implementation(project(":shared"))
    implementation(project(":design"))
    implementation(libs.coil.compose)
    implementation(libs.coil.network.okhttp)
    implementation("com.squareup.okhttp3:okhttp:4.12.0")
    // The codes the TV shows for the phone.
    implementation(libs.zxing.core)
    implementation(libs.androidx.core.ktx)
    implementation(libs.androidx.lifecycle.runtime.ktx)
    implementation(libs.androidx.activity.compose)
    implementation(platform(libs.androidx.compose.bom))
    implementation(libs.androidx.ui)
    implementation(libs.androidx.foundation)
    implementation(libs.androidx.material3)
    implementation(libs.kotlinx.coroutines.android)
    if (store == "play") {
        implementation(libs.billing)
        // Play Services pulls androidx.fragment 1.1.0 in; the release lint check for the ActivityResult API rejects anything below 1.3.0.
        constraints { implementation("androidx.fragment:fragment:1.5.4") { because("lint needs fragment 1.3.0 or newer for the ActivityResult API") } }
    }
    testImplementation("junit:junit:4.13.2")
    testImplementation("org.robolectric:robolectric:${libs.versions.robolectric.get()}")
    testImplementation("androidx.compose.ui:ui-test-junit4")
    debugImplementation("androidx.compose.ui:ui-test-manifest")
}
