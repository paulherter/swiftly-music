package de.paulherter.swiftly.music

import android.content.Context

/** The packages straight from us sell nothing and carry no billing library, so they never ask for support (as the player's). */
@Suppress("UNUSED_PARAMETER")
internal fun storeChannel(context: Context, buyer: SupportBuyer): SupportChannel = NoStore

/**
 * **The way to the support** in the packages straight from us: a code for the phone with the purchase. "Swiftly unterstützen" opens it.
 * The words live here and in `phone/src/shareDirect/assets`, because none of them may be in the build for Google Play.
 */
internal object Way {
    const val BY_CODE = true
    const val TITLE = "Swiftly unterstützen"
    const val LINE = "Unterstützer wirst du in Swiftly aus Google Play oder dem App Store. Dann scann hier den Code."
    const val TV_LINE = "Scann den Code mit dem Handy."
}
