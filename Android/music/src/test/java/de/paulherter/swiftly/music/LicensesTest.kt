package de.paulherter.swiftly.music

import android.app.Application
import de.paulherter.swiftly.shared.LicenseState
import java.io.File
import kotlinx.coroutines.runBlocking
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.annotation.Config

/** "Open-Source-Lizenzen", read from the assets the app is packed with. */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [34], application = Application::class)
class LicensesTest {
    private val app = RuntimeEnvironment.getApplication()
    private val parts = runBlocking { licensesHere(app) }

    @Test fun thePackageCarriesTheListAndEveryText() {
        assertTrue("no list in the package", parts.isNotEmpty())
        for (part in parts) for (file in part.texts) assertNotNull("${part.id}: $file", LicenseState.text(app, file))
    }

    @Test fun thePlayersVideoPartsAreNotInMusic() {
        val ids = parts.map { it.id }
        assertEquals(emptyList<String>(), ids.filter { it in listOf("media3", "ffmpeg-android", "aetherengine", "vlckit", "libmpv-linux", "lottie-android", "swift-runtime", "androidx-player", "inter") })
    }

    /** What no build file names: the font, the icons and the service marks, and what is linked into the Rust library. */
    @Test fun theFontTheIconsAndTheSoundAreNamed() {
        assertEquals(emptyList<String>(), listOf("onest", "lucide", "figma-squircle", "jellyfin-logo", "navidrome-logo", "rust-core", "symphonia", "libopus") - parts.map { it.id }.toSet())
    }

    @Test fun aLicenceWithoutAnIdentifierIsShownByItsName() {
        fun part(more: String) = LicenseState.read("""{"bausteine": [{"id": "a", "name": "A", "version": "1", "spdx": "LicenseRef-A", "urheber": "", "quelle": "", "plattformen": ["android"], "texte": []$more}],
            "angebot": {"titel": "", "abschnitte": [], "quelle_swiftly": ""}}""").components.single()
        assertEquals("Name and Logo Guidelines", part(", \"lizenz\": \"Name and Logo Guidelines\"").licenseShown)
        assertEquals("LicenseRef-A", part("").licenseShown)
    }

    /** A library in the build files of `:music`, or of a module it takes in, without its licence fails here. */
    @Test fun everyDirectDependencyHasItsLicence() {
        val used = dependencies("music")
        assertTrue("the build files were not read: $used", used.any { it.startsWith("io.coil-kt") } && used.any { it.startsWith("net.java.dev.jna") })
        for (library in used) {
            val id = LICENCES.entries.firstOrNull { library.startsWith(it.key) }?.value
            assertNotNull("$library: add it to LICENSES/components.json and to this test", id)
            val part = parts.firstOrNull { it.id == id }
            assertNotNull("$library: $id is not in Music's list", part)
            val version = library.substringAfterLast(':')
            if (id in SAME_VERSION) assertTrue("$library: the list says ${part!!.version}", version in part!!.version)
        }
    }

    /** `group:name:version` of what [module] ships, with the modules it takes in. */
    private fun dependencies(module: String, seen: MutableSet<String> = mutableSetOf()): Set<String> {
        if (!seen.add(module)) return emptySet()
        // A unit test runs in its module's folder.
        val build = File("../$module/build.gradle.kts").readLines().map { it.trim() }.filter { SHIPS.containsMatchIn(it) }
        return build.flatMapTo(mutableSetOf()) { line ->
            val inner = Regex("""project\(":([\w-]+)"\)""").find(line)?.groupValues?.get(1)
            val plain = Regex("""\("([^"]+:[^"]+)"\)""").find(line)?.groupValues?.get(1)
            val alias = Regex("""libs\.([\w.]+)""").find(line)?.groupValues?.get(1)
            when {
                inner != null -> dependencies(inner, seen)
                plain != null -> setOf(plain.substringBefore('@'))
                alias != null -> setOf(catalog.getValue(alias))
                else -> error("cannot read: $line")
            }
        }
    }

    /** The version catalog by the names the build files use. */
    private val catalog: Map<String, String> by lazy {
        val lines = File("../gradle/libs.versions.toml").readLines()
        val versions = lines.mapNotNull { Regex("^(\\w+) = \"([^\"]+)\"").find(it)?.destructured?.let { (name, version) -> name to version } }.toMap()
        lines.mapNotNull { Regex("""^([\w-]+) = \{ group = "([^"]+)", name = "([^"]+)"(?:, version\.ref = "(\w+)")?""").find(it)?.destructured }
            .associate { (alias, group, name, version) -> alias.replace('-', '.') to "$group:$name:${versions[version].orEmpty()}" }
    }

    private companion object {
        val SHIPS = Regex("""^(api|implementation|runtimeOnly)\(""")
        val LICENCES = mapOf("androidx." to "androidx", "io.coil-kt" to "coil", "com.squareup.okhttp3" to "okhttp", "com.google.zxing" to "zxing", "dev.chrisbanes.haze" to "haze",
                             "net.java.dev.jna" to "jna", "com.android.billingclient" to "play-billing", "org.jetbrains.kotlin" to "kotlin")
        /** The list names exactly the version of the build files; the others are raised by what else needs them. */
        val SAME_VERSION = setOf("coil", "zxing", "haze", "jna", "play-billing")
    }
}
