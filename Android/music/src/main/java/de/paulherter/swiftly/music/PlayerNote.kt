package de.paulherter.swiftly.music

import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.net.Uri

/**
 * **What Swiftly Player on this device passes on**: whether someone supports it, with the look and the gifts, as the text the core reads
 * (`followPlayer`). Only read, never written. The other side is the player's own provider.
 */
object PlayerNote {
    /**
     * **The keys a real Swiftly Player is signed with**: SHA-256 of the certificate, one line each. The same list stands in the player.
     * A key that is missing here means: not unlocked.
     */
    val KEYS = listOf(
        // Packages straight from us.
        "df798727f77309a6e0e628137245cf31068274ed1a9c27d0e29e09819955227f",
        // The player from Google Play, which signs with its own key (read from the published 1.1.1.1).
        "726193bbab2c6fedccb14058a341b2c5e7df0d1a6b47ce7c87eff29eced4478f",
    )

    private const val PLAYER = "de.paulherter.swiftly"
    private const val PLACE = "$PLAYER.passedon"

    /** The note, or null: no player, a strange one, an old one, or it did not answer. Starts the player's process, so never on the main thread. */
    fun read(context: Context): String? = answer({ trusted(context) }) {
        context.contentResolver.call(PLACE, "support", null, null)?.getString("json")
    }

    /** Nothing is asked of a stranger, and whatever goes wrong means there is no note. */
    internal fun answer(trusted: () -> Boolean, ask: () -> String?): String? = runCatching { if (trusted()) ask() else null }.getOrNull()

    /** [signed]: whether the player's package carries this certificate. [sibling]: it is signed as this app is, which counts in debug builds only. */
    internal fun known(signed: (ByteArray) -> Boolean, sibling: () -> Boolean, debug: Boolean = BuildConfig.DEBUG): Boolean = KEYS.any { signed(bytes(it)) } || debug && sibling()

    internal fun bytes(key: String): ByteArray = key.chunked(2) { it.toString().toInt(16).toByte() }.toByteArray()

    /** Opens a scanned code in the player, at its own address for one (`swiftly://t#CODE`). */
    internal fun connects(code: String): Intent = Intent(Intent.ACTION_VIEW, Uri.parse("swiftly://t#$code")).setPackage(PLAYER).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)

    /** Swiftly Player is here, and it is the real one. */
    internal fun trusted(context: Context): Boolean {
        val packages = context.packageManager
        // Any app may give its provider this name: the one that answers has to be the player.
        if (packages.resolveContentProvider(PLACE, 0)?.packageName != PLAYER) return false
        return known({ packages.hasSigningCertificate(PLAYER, it, PackageManager.CERT_INPUT_SHA256) },
                     { packages.checkSignatures(context.packageName, PLAYER) == PackageManager.SIGNATURE_MATCH })
    }
}
