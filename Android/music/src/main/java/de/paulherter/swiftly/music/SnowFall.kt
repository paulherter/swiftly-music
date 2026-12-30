package de.paulherter.swiftly.music

import android.provider.Settings
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.runtime.Composable
import androidx.compose.runtime.compositionLocalOf
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import de.paulherter.swiftly.design.parts.WinterSnowBehind
import de.paulherter.swiftly.design.parts.WinterSnowFront

// Winter's snow on the root pages (the player's `SnowFall.kt`): Start, Bibliothek and Suche. The look decides whether it snows (`Looks.snows`).

/** The worn look brings snow, today, and its switch is on. */
internal val LocalSnows = compositionLocalOf { false }

/** Something of the root page may be seen. Covered whole the snow stands, and it goes on from there; a root page under others is not drawn at all. */
internal val LocalRootSeen = compositionLocalOf { true }

/** Neither the player nor the tablet's profile covers the pages whole: it falls on while they come, and from the first frame of their way back. */
internal val Navigation.rootSeen: Boolean get() = !(playerOpen && playerArrived) && !(profile != null && profileArrived)

/** Behind what the page shows, over its ground. */
@Composable
internal fun SnowBehind() { if (LocalSnows.current) WinterSnowBehind(LocalRootSeen.current, Modifier.fillMaxSize(), snowStands()) }

/** The crystals in front of the page. */
@Composable
internal fun SnowFront() { if (LocalSnows.current) WinterSnowFront(LocalRootSeen.current, Modifier.fillMaxSize(), snowStands()) }

/** "Remove animations": one still picture instead of none. */
@Composable
private fun snowStands(): Boolean = Settings.Global.getFloat(LocalContext.current.contentResolver, Settings.Global.ANIMATOR_DURATION_SCALE, 1f) == 0f
