package de.paulherter.swiftly.music

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.text.BasicText
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import de.paulherter.swiftly.design.SwiftlyTokens
import de.paulherter.swiftly.design.swiftlyText
import de.paulherter.swiftly.music.core.DownloadState
import de.paulherter.swiftly.music.core.ImageUrls
import de.paulherter.swiftly.shared.Theme

/** The measures of a song on the tablet (iOS `WideMetric`). */
internal object WideSong {
    val row = 56.dp
    val cover = SwiftlyTokens.Size.controlHeight.dp
    val mark = 18.dp
    /** From here a row names its album. */
    val albumFrom = 720.dp

    /** The number in front of a song: "1000" needs more room. */
    fun numberColumn(count: Int): Dp = if (count >= 1000) 58.dp else 52.dp
}

/** Its place in the list, and how wide the column of the places is. */
class SongNumber(val value: Int, val width: Dp)

/** **A song on the tablet** (iOS `WideSongLine`): its place in the list, cover and words, where there is room the album, the time, the plus of a marked song. */
@Composable
internal fun WideSongLine(title: String, line: String?, images: ImageUrls?, playing: Boolean, download: DownloadState, duration: String?, album: String?, number: SongNumber?,
                          modifier: Modifier, plus: SongPlus? = null, more: () -> Unit) {
    val density = LocalDensity.current
    var roomy by remember { mutableStateOf(false) }
    val quiet = swiftlyText(SwiftlyTokens.TypeScale.captionDefault).copy(color = Theme.fontQuiet)
    Row(modifier.fillMaxWidth().padding(horizontal = Theme.edgeSpacing).onSizeChanged { roomy = with(density) { it.width.toDp() } > WideSong.albumFrom }.heightIn(min = WideSong.row),
        verticalAlignment = Alignment.CenterVertically) {
        if (number != null) Box(Modifier.width(number.width), contentAlignment = Alignment.Center) { NumberMark(number.value, playing) } else Spacer(Modifier.width(SwiftlyTokens.Spacing.sm.dp))
        Row(Modifier.weight(1f), Arrangement.spacedBy(SwiftlyTokens.Spacing.md.dp), Alignment.CenterVertically) {
            Cover(images?.small, Modifier.size(WideSong.cover), SwiftlyTokens.Radius.thumb.dp, 20.dp)
            Column(Modifier.weight(1f), Arrangement.spacedBy(2.dp)) {
                BasicText(title, style = swiftlyText(SwiftlyTokens.TypeScale.labelRowTitle).copy(color = if (playing) Theme.accent else Theme.font), maxLines = 1, overflow = TextOverflow.Ellipsis)
                line?.let { BasicText(it, style = quiet, maxLines = 1, overflow = TextOverflow.Ellipsis) }
            }
        }
        // Two halves: the album begins at the same place in every row.
        val named = album.takeIf { roomy }
        Row(if (named != null) Modifier.weight(1f) else Modifier, verticalAlignment = Alignment.CenterVertically) {
            if (named != null) BasicText(named, Modifier.weight(1f).padding(start = SwiftlyTokens.Spacing.md.dp), quiet, maxLines = 1, overflow = TextOverflow.Ellipsis)
            if (playing && number == null) Box(Modifier.padding(start = SwiftlyTokens.Spacing.md.dp)) { PlayingWaves(WideSong.mark) }
            WideSongEnd(download, duration)
        }
        RowPlus(plus)
        MoreButton(more)
    }
}

/** The number, or the waves of the song that plays. */
@Composable
internal fun NumberMark(number: Int, playing: Boolean) =
    if (playing) PlayingWaves(WideSong.mark)
    else BasicText(number.toString(), style = swiftlyText(SwiftlyTokens.TypeScale.bodyDefault).copy(color = Theme.fontVeryQuiet, fontFeatureSettings = "tnum"), maxLines = 1, softWrap = false)

/** What a song's row on the tablet ends with, before its "…". */
@Composable
internal fun WideSongEnd(download: DownloadState, duration: String?) =
    Row(Modifier.padding(start = SwiftlyTokens.Spacing.md.dp, end = SwiftlyTokens.Spacing.sm.dp), Arrangement.spacedBy(SwiftlyTokens.Spacing.md.dp), Alignment.CenterVertically) {
        DownloadMark(download)
        duration?.let { BasicText(it, style = swiftlyText(SwiftlyTokens.TypeScale.captionDefault).copy(color = Theme.fontQuiet, fontFeatureSettings = "tnum"), maxLines = 1, softWrap = false) }
    }
