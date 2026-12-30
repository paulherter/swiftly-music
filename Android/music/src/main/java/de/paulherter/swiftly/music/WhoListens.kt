package de.paulherter.swiftly.music

import androidx.activity.compose.BackHandler
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.EnterTransition
import androidx.compose.animation.fadeOut
import androidx.compose.foundation.background
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.pager.HorizontalPager
import androidx.compose.foundation.pager.rememberPagerState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.text.BasicText
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import de.paulherter.swiftly.design.SwiftlyTokens
import de.paulherter.swiftly.design.parts.SwiftlyBackdropMode
import de.paulherter.swiftly.design.parts.SwiftlyButton
import de.paulherter.swiftly.design.parts.SwiftlyButtonMode
import de.paulherter.swiftly.design.parts.SwiftlyButtonStyle
import de.paulherter.swiftly.design.parts.SwiftlyPageBackdrop
import de.paulherter.swiftly.design.parts.SwiftlySwitcher
import de.paulherter.swiftly.design.parts.SwiftlySwitcherMode
import de.paulherter.swiftly.design.parts.SwiftlySwitcherPerson
import de.paulherter.swiftly.design.swiftlyText
import de.paulherter.swiftly.music.core.MusicSettingsIntent
import de.paulherter.swiftly.shared.Motion
import de.paulherter.swiftly.shared.Theme
import de.paulherter.swiftly.shared.translated

private var decided = false

/** Asks once per process, in the first frame; never when music already plays. */
internal fun asks(session: MusicSession): Boolean {
    if (decided) return false
    decided = true
    return !MusicProof.runs && session.settings.askWho && session.accounts.size > 1 && session.now.trackId == null
}

/** **"Wer hört?" at a cold start** (iOS `WhoListens`): the people in the middle, one page per server. */
@Composable
fun WhoListensAtLaunch(session: MusicSession) {
    var open by remember { mutableStateOf(asks(session)) }
    // As the accounts stood when the question came: a switch must not reorder the people under the finger.
    val servers = remember { session.accounts.groupBy { it.key.substringBefore("|") }.values.toList() }
    val close = { open = false }
    BackHandler(open, close)
    AnimatedVisibility(open, enter = EnterTransition.None, exit = fadeOut(Motion.change())) {
        Box(Modifier.fillMaxSize().background(Theme.reason).pointerInput(Unit) { detectTapGestures { } }) {
            SwiftlyPageBackdrop(SwiftlyBackdropMode.Home, Modifier.align(Alignment.TopCenter), glow = formGlow(SignInGlow))
            val pager = rememberPagerState(servers.indexOfFirst { people -> people.any { it.active } }.coerceAtLeast(0)) { servers.size }
            Column(Modifier.align(Alignment.Center).statusBarsPadding(), horizontalAlignment = Alignment.CenterHorizontally) {
                BasicText(translated("Wer hört?"), Modifier.semantics { heading() }, swiftlyText(SwiftlyTokens.TypeScale.titleLarge).copy(color = Theme.font))
                BasicText(servers.getOrNull(pager.currentPage)?.firstOrNull()?.serverName.orEmpty(), Modifier.padding(top = SwiftlyTokens.Spacing.xs.dp, bottom = SwiftlyTokens.Spacing.xl.dp),
                          swiftlyText(SwiftlyTokens.TypeScale.captionDefault).copy(color = Theme.fontVeryQuiet), maxLines = 1)
                HorizontalPager(pager, verticalAlignment = Alignment.Top, userScrollEnabled = servers.size > 1) { page ->
                    SwiftlySwitcher(SwiftlySwitcherMode.Stage, servers[page].map { SwiftlySwitcherPerson(it.key, it.userName, image = it.imageUrl, active = it.active) },
                                    accent = Theme.accent, pick = { key -> if (key != session.active?.key) session.switchTo(key); close() })
                }
                if (servers.size > 1) Row(Modifier.padding(top = SwiftlyTokens.Spacing.lg.dp), Arrangement.spacedBy(SwiftlyTokens.Spacing.sm.dp)) {
                    for (at in servers.indices) Box(Modifier.size(6.dp).background(if (at == pager.currentPage) Theme.font else Theme.fontVeryQuiet, CircleShape))
                }
            }
            SwiftlyButton(translated("Nicht mehr fragen"), SwiftlyButtonStyle(SwiftlyButtonMode.Secondary, stretches = false), { session.send(MusicSettingsIntent.SetAskWho(false)); close() },
                          Modifier.align(Alignment.BottomCenter).navigationBarsPadding().padding(bottom = SwiftlyTokens.Spacing.xl.dp))
        }
    }
}
