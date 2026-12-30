package de.paulherter.swiftly.music

import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier

/**
 * **The build without connecting devices** (every build unless Gradle gets `-Pshare=true`). The same names as `src/share`, all empty: nothing
 * of the feature is compiled in, and the core underneath does not contain it either.
 */
@Suppress("UNUSED_PARAMETER")
class Share(session: MusicSession) {
    internal val ended: String? = null
    fun inFront() = Unit
    fun storeAnswered() = Unit

    @Composable internal fun LinkWatcher(navigation: Navigation) = Unit
    @Composable internal fun Page(shell: Shell, page: SettingsPage) = Unit
    @Composable internal fun ProfileRows(open: (SettingsPage) -> Unit, mark: (SettingsPage) -> Modifier) = Unit
    @Composable internal fun SheetRow() = Unit

    internal companion object { const val BUILT = false }
}
