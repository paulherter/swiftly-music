package de.paulherter.swiftly.music.tv

import android.view.KeyEvent
import androidx.activity.ComponentActivity
import androidx.compose.ui.Modifier
import androidx.compose.ui.input.key.onKeyEvent
import androidx.compose.ui.input.key.onPreviewKeyEvent

// The remote's rules the Player has on the TV (`Android/phone` TvBack.kt), as own parts: Music does not depend on its module.

/** Back acts on release, and only once: held or repeated it does nothing more. Always taken, so the system does not answer it too. */
internal fun ComponentActivity.backKey(event: KeyEvent): Boolean {
    if (event.keyCode != KeyEvent.KEYCODE_BACK && event.keyCode != KeyEvent.KEYCODE_ESCAPE) return false
    if (event.action == KeyEvent.ACTION_UP && !event.isCanceled) onBackPressedDispatcher.onBackPressed()
    return true
}

/**
 * **After a long press the rest of that press belongs to nobody.** What it opened gets the focus while the remote still sends repeats and
 * the release; both would press the first row there.
 */
internal object KeysLock {
    private val held = HashSet<Int>()
    private val locked = HashSet<Int>()

    fun afterLongPress() { locked.addAll(held) }

    /** True: taken, nobody else gets it. */
    fun check(event: KeyEvent): Boolean {
        val code = event.keyCode
        return when (event.action) {
            KeyEvent.ACTION_DOWN -> if (event.repeatCount == 0) { held.add(code); locked.remove(code); false } else code in locked
            KeyEvent.ACTION_UP -> { held.remove(code); locked.remove(code) }
            else -> false
        }
    }
}

/** The keys that move or press something on the screen; volume, home and the playback keys are none of them. */
internal fun touchesScreen(code: Int): Boolean = when (code) {
    KeyEvent.KEYCODE_DPAD_UP, KeyEvent.KEYCODE_DPAD_DOWN, KeyEvent.KEYCODE_DPAD_LEFT, KeyEvent.KEYCODE_DPAD_RIGHT, KeyEvent.KEYCODE_DPAD_CENTER,
    KeyEvent.KEYCODE_ENTER, KeyEvent.KEYCODE_NUMPAD_ENTER, KeyEvent.KEYCODE_SPACE, KeyEvent.KEYCODE_MENU, KeyEvent.KEYCODE_INFO -> true
    else -> false
}

/** Holding OK for as long as the system calls long, or with [menuKey] the remote's menu key, does [act]. The press itself goes on to whoever has it. */
internal fun Modifier.heldKey(menuKey: Boolean = false, act: () -> Unit): Modifier = onPreviewKeyEvent { event ->
    val key = event.nativeKeyEvent
    val menu = menuKey && key.keyCode == KeyEvent.KEYCODE_MENU
    when {
        key.action != KeyEvent.ACTION_DOWN -> menu
        menu -> { if (key.repeatCount == 0) act(); true }
        isOk(key.keyCode) && key.repeatCount == 1 -> { act(); true }
        else -> false
    }
}

/** The menu key where the focused thing has no menu of its own: the page's. */
internal fun Modifier.menuKey(open: () -> Unit): Modifier = onKeyEvent { event ->
    val key = event.nativeKeyEvent
    if (key.keyCode != KeyEvent.KEYCODE_MENU) return@onKeyEvent false
    if (key.action == KeyEvent.ACTION_DOWN && key.repeatCount == 0) open()
    true
}

internal fun isOk(code: Int): Boolean = code == KeyEvent.KEYCODE_DPAD_CENTER || code == KeyEvent.KEYCODE_ENTER || code == KeyEvent.KEYCODE_NUMPAD_ENTER
internal fun isPlayKey(code: Int): Boolean = code == KeyEvent.KEYCODE_MEDIA_PLAY_PAUSE || code == KeyEvent.KEYCODE_MEDIA_PLAY || code == KeyEvent.KEYCODE_HEADSETHOOK
