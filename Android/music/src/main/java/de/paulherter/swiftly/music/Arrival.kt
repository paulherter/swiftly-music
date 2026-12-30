package de.paulherter.swiftly.music

import android.view.accessibility.AccessibilityManager
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.text.BasicText
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import de.paulherter.swiftly.design.SwiftlyTokens
import de.paulherter.swiftly.design.parts.SwiftlyButton
import de.paulherter.swiftly.design.parts.SwiftlyButtonMode
import de.paulherter.swiftly.design.parts.SwiftlyButtonSize
import de.paulherter.swiftly.design.parts.SwiftlyButtonStyle
import de.paulherter.swiftly.design.parts.SwiftlyGlass
import de.paulherter.swiftly.design.parts.SwiftlyNoticeCard
import de.paulherter.swiftly.design.parts.swiftlyGlass
import de.paulherter.swiftly.design.smoothRoundedShape
import de.paulherter.swiftly.design.swiftlyText
import de.paulherter.swiftly.music.core.CollectionAction
import de.paulherter.swiftly.music.core.CollectionKind
import de.paulherter.swiftly.music.core.OutsideAlbumScreen
import de.paulherter.swiftly.music.core.OutsideKind
import de.paulherter.swiftly.music.core.RequestArrival
import de.paulherter.swiftly.music.core.RequestsIntent
import de.paulherter.swiftly.shared.Glyph
import de.paulherter.swiftly.shared.Motion
import de.paulherter.swiftly.shared.Theme
import de.paulherter.swiftly.shared.translated
import kotlinx.coroutines.delay

private const val PHONE_MS = 4000L
private const val WIDE_MS = 6000L

/** **Asked-for music is there** (iOS `ArrivalBanner`, `WideArrival`): a card over the player for a moment; with a screen reader it stays until it is closed. */
@Composable
fun Arrival(shell: Shell, modifier: Modifier) {
    val session = shell.session
    val arrival = if (session.requestsOn) session.requests.view.arrivals.firstOrNull() else null
    // The last one stays drawn on its way out.
    val last = remember { arrayOfNulls<RequestArrival>(1) }
    if (arrival != null) last[0] = arrival
    AnimatedVisibility(arrival != null, modifier, fadeIn(Motion.change()), fadeOut(Motion.change())) {
        val shown = arrival ?: last[0] ?: return@AnimatedVisibility
        val close = { session.requests.send(RequestsIntent.DismissArrival(shown.key)) }
        val context = LocalContext.current
        LaunchedEffect(shown.key) {
            delay(if (shell.wide) WIDE_MS else PHONE_MS)
            if (context.getSystemService(AccessibilityManager::class.java)?.isTouchExplorationEnabled != true) close()
        }
        val picture = shown.imageUrl ?: session.mine().firstOrNull { it.key == shown.key }?.imageUrl
        session.lendsAccess(picture)
        val spoken = Modifier.semantics { liveRegion = LiveRegionMode.Polite }
        if (shell.wide) WideCard(shell, shown, picture, close, spoken)
        else {
            val page = outsideRoute(shown.key)
            SwiftlyNoticeCard(translated("„%s“ ist da", shown.title), translated(if (page == null) "Schließen" else "Anzeigen"), { close(); shell.open(page) }, translated("Schließen"), close,
                              slot(Glyph.Cross, 12f), spoken.padding(horizontal = Theme.edgeSpacing), translated("Deine Anfrage"),
                              picture = { Cover(picture, Modifier.fillMaxSize(), glyph = if (shown.kind == OutsideKind.ARTIST) Glyph.Person else Glyph.Waveform) })
        }
    }
}

@Composable
private fun WideCard(shell: Shell, arrival: RequestArrival, picture: String?, close: () -> Unit, modifier: Modifier) {
    val requests = shell.session.requests
    // The arrival carries no library id: the album's page knows it.
    if (arrival.key.startsWith("album:")) DisposableEffect(arrival.key) {
        requests.send(RequestsIntent.OpenAlbum(arrival.key)); onDispose { requests.send(RequestsIntent.CloseAlbum(arrival.key)) }
    }
    val artist = arrival.kind == OutsideKind.ARTIST
    val album = (requests.view.albums.firstOrNull { it.key == arrival.key }?.screen as? OutsideAlbumScreen.Loaded)?.album
    val library = if (artist) null else arrival.libraryId ?: album?.libraryId
    val page = outsideRoute(arrival.key)
    Row(modifier.widthIn(max = 400.dp).fillMaxWidth().height(76.dp).swiftlyGlass(SwiftlyGlass.Level.Menue, smoothRoundedShape(SwiftlyTokens.Radius.menu.dp)).padding(horizontal = SwiftlyTokens.Spacing.md.dp),
        Arrangement.spacedBy(SwiftlyTokens.Spacing.md.dp), Alignment.CenterVertically) {
        Cover(picture, Modifier.size(52.dp).clip(if (artist) CircleShape else smoothRoundedShape(SwiftlyTokens.Radius.small.dp)), glyph = if (artist) Glyph.Person else Glyph.Waveform)
        Column(Modifier.weight(1f), Arrangement.spacedBy(2.dp)) {
            BasicText(translated("„%s“ ist da", arrival.title), style = swiftlyText(SwiftlyTokens.TypeScale.labelRowTitle, fixed = true).copy(color = Color.White), maxLines = 1, overflow = TextOverflow.Ellipsis)
            BasicText(translated("Deine Anfrage"), style = swiftlyText(SwiftlyTokens.TypeScale.captionDefault, fixed = true).copy(color = Color.White), maxLines = 1)
        }
        val style = SwiftlyButtonStyle(SwiftlyButtonMode.Primary, SwiftlyButtonSize.Compact, stretches = false, look = ButtonLook)
        // It plays where the library's album is known, else it shows the page.
        if (library != null) SwiftlyButton(translated("Abspielen"), style, { close(); shell.run(collectionRef(CollectionKind.ALBUM, library, arrival.title), CollectionAction.PLAY) })
        else if (page != null) SwiftlyButton(translated("Anzeigen"), style, { close(); shell.open(page) })
        Box { GlyphButton(Glyph.Cross, translated("Schließen"), 16.dp, Color.White, action = close) }
    }
}
