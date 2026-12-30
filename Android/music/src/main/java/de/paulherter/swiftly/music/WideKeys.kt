package de.paulherter.swiftly.music

import android.view.KeyEvent
import androidx.activity.compose.LocalOnBackPressedDispatcherOwner
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.ui.platform.LocalView
import androidx.core.view.ViewCompat
import de.paulherter.swiftly.music.core.PlayerIntent

/**
 * **A keyboard** (iOS `keyboardShortcuts`): space plays and pauses, Ctrl with the arrows changes the song, Ctrl+F searches, Ctrl+, opens the
 * settings, Ctrl+[ goes back. Only what nothing else took comes here, so a space in a field stays a space. Escape is the system's way back.
 */
@Composable
internal fun MusicKeys(session: MusicSession, navigation: Navigation) {
    val view = LocalView.current
    val system by rememberUpdatedState(LocalOnBackPressedDispatcherOwner.current?.onBackPressedDispatcher)
    DisposableEffect(view, session, navigation) {
        val listener = ViewCompat.OnUnhandledKeyEventListenerCompat { _, event ->
            val run = keyDeed(event.keyCode, event.isCtrlPressed || event.isMetaPressed, session.shown.trackId != null) ?: return@OnUnhandledKeyEventListenerCompat false
            if (event.action == KeyEvent.ACTION_DOWN && event.repeatCount == 0) when (run) {
                KeyDeed.Toggle -> session.control(PlayerIntent.Toggle)
                KeyDeed.Next -> session.control(PlayerIntent.Next)
                KeyDeed.Previous -> session.control(PlayerIntent.Previous)
                KeyDeed.Search -> { navigation.playerOpen = false; navigation.search() }
                KeyDeed.Settings -> { navigation.playerOpen = false; navigation.open(MusicRoute.Settings(SettingsPage.Profile)) }
                KeyDeed.Back -> system?.onBackPressed()
            }
            true
        }
        ViewCompat.addOnUnhandledKeyEventListener(view, listener)
        onDispose { ViewCompat.removeOnUnhandledKeyEventListener(view, listener) }
    }
}

internal enum class KeyDeed { Toggle, Next, Previous, Search, Settings, Back }

/** What a key asks for; null: nothing of ours. */
internal fun keyDeed(code: Int, control: Boolean, plays: Boolean): KeyDeed? = when (code) {
    KeyEvent.KEYCODE_SPACE -> KeyDeed.Toggle.takeIf { plays && !control }
    KeyEvent.KEYCODE_DPAD_RIGHT -> KeyDeed.Next.takeIf { plays && control }
    KeyEvent.KEYCODE_DPAD_LEFT -> KeyDeed.Previous.takeIf { plays && control }
    KeyEvent.KEYCODE_F -> KeyDeed.Search.takeIf { control }
    KeyEvent.KEYCODE_COMMA -> KeyDeed.Settings.takeIf { control }
    KeyEvent.KEYCODE_LEFT_BRACKET -> KeyDeed.Back.takeIf { control }
    else -> null
}
