package de.paulherter.swiftly.music.tv

import androidx.compose.runtime.Composable
import de.paulherter.swiftly.design.parts.SwiftlyTvPress
import de.paulherter.swiftly.music.MusicSession
import de.paulherter.swiftly.music.SettingsPage

// The build without connecting devices: the same names as `src/share`, all empty.

internal fun tvShareCover(@Suppress("UNUSED_PARAMETER") page: SettingsPage): TvSettingsCover? = null
internal fun tvShareSpot(@Suppress("UNUSED_PARAMETER") session: MusicSession): TvSettingsLeft? = null
@Suppress("UNUSED_PARAMETER") @Composable internal fun TvShareRows(session: MusicSession, places: TvPlaces, open: (TvSettingsCover) -> Unit) = Unit
@Suppress("UNUSED_PARAMETER") @Composable internal fun TvShareExtra(press: SwiftlyTvPress, open: () -> Unit) = Unit
@Suppress("UNUSED_PARAMETER") @Composable internal fun TvDevicesPage(session: MusicSession, close: () -> Unit) = Unit
@Suppress("UNUSED_PARAMETER") @Composable internal fun TvReceivePage(session: MusicSession, received: () -> Unit, close: () -> Unit) = Unit
