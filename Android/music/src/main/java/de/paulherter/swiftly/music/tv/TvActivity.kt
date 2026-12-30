package de.paulherter.swiftly.music.tv

import android.app.UiModeManager
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.content.res.Configuration
import android.os.Bundle
import android.view.KeyEvent
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.EnterTransition
import androidx.compose.animation.fadeOut
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.unit.Density
import androidx.core.view.WindowCompat
import de.paulherter.swiftly.music.LookTones
import de.paulherter.swiftly.music.MainActivity
import de.paulherter.swiftly.music.MusicApplication
import de.paulherter.swiftly.music.MusicParts
import de.paulherter.swiftly.music.MusicProof
import de.paulherter.swiftly.music.LocalNoCover
import de.paulherter.swiftly.music.LocalSongRuns
import de.paulherter.swiftly.music.MusicRoute
import de.paulherter.swiftly.music.MusicSession
import de.paulherter.swiftly.music.route
import de.paulherter.swiftly.music.Navigation
import de.paulherter.swiftly.music.core.MusicSettingsIntent
import de.paulherter.swiftly.music.core.SignInIntent
import de.paulherter.swiftly.music.core.SignInStep
import de.paulherter.swiftly.music.shown
import de.paulherter.swiftly.shared.Motion
import de.paulherter.swiftly.shared.ProvideSwiftlyDesignEnvironment
import de.paulherter.swiftly.shared.Theme

/** A television, whichever way it says so. */
val Context.isTv: Boolean
    get() = packageManager.hasSystemFeature(PackageManager.FEATURE_LEANBACK) || packageManager.hasSystemFeature("amazon.hardware.fire_tv")
        || getSystemService(UiModeManager::class.java)?.currentModeType == Configuration.UI_MODE_TYPE_TELEVISION

/** **The app's window on a TV.** Session, models, sound and services are the phone's; only what is on the screen is its own. */
class TvActivity : ComponentActivity() {
    private lateinit var session: MusicSession

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        // The pages with a field move up themselves when the keyboard comes.
        WindowCompat.setDecorFitsSystemWindows(window, false)
        MusicProof.read(intent)
        session = (application as MusicApplication).session
        session.looks.endSeasonIfOver()
        take(intent)
        setContent {
            ProvideSwiftlyDesignEnvironment { TvScreen { CompositionLocalProvider(LocalSongRuns provides { session.shown.playing }, LocalNoCover provides { BoxWithConstraints(Modifier.fillMaxSize()) { TvNoCover(Modifier.fillMaxSize(), maxWidth, it) } }) { LookTones(session.looks) { MusicParts { TvRoot(session) } } } } }
        }
    }

    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        take(intent)
    }

    override fun onStart() { super.onStart(); session.front(true) }
    /** Bought on another device meanwhile: the store is asked again. */
    override fun onRestart() { super.onRestart(); session.support.channel.refresh() }
    override fun onStop() { session.front(false); super.onStop() }

    override fun dispatchKeyEvent(event: KeyEvent): Boolean = KeysLock.check(event) || backKey(event) || super.dispatchKeyEvent(event)

    private fun take(intent: Intent?) { if (intent?.action == MainActivity.OpenPlayer) session.playerRequested = true }
}

/** The screen is 1920 dp wide whatever the box says, so one dp is one point of the Apple TV design ([TvSpec]). */
@Composable
internal fun TvScreen(content: @Composable () -> Unit) {
    LocalConfiguration.current
    val width = LocalContext.current.resources.displayMetrics.widthPixels
    CompositionLocalProvider(LocalDensity provides Density(width / TvSpec.screenWidth.value, 1f), content = content)
}

/** The question who listens, the sign-in until there is an account, then the app (as `MusicTVRoot`). */
@Composable
internal fun TvRoot(session: MusicSession) {
    val scope = rememberCoroutineScope()
    val navigation = remember { Navigation(scope) }
    val account = session.active
    var known by remember { mutableStateOf(account?.key) }
    LaunchedEffect(account?.key) {
        // Changed in the profile, the profile stays and shows the new one. The pages under it were the other account's.
        val stays = account != null && navigation.stack.pages.lastOrNull()?.route is MusicRoute.Settings
        if (known != null && known != account?.key) { if (stays) navigation.stack.keepTop() else navigation.reset() }
        known = account?.key
    }
    LaunchedEffect(session.playerRequested) { if (session.playerRequested) { session.playerRequested = false; navigation.playerOpen = session.shown.trackId != null } }
    LaunchedEffect(Unit) { MusicProof.run(session, navigation) }
    // What was bought, and whether something is sold here, only the store can say.
    LaunchedEffect(Unit) { session.support.channel.connect() }
    // There is no switch for the lyrics any more: whoever had them off has them again.
    LaunchedEffect(account?.key, session.settings.lyrics) { if (account != null && !session.settings.lyrics) session.send(MusicSettingsIntent.SetLyrics(true)) }
    // A sign-in that ran out is asked for at once; back leaves it for what still works without.
    val expired = account != null && tvAsksAgain(account)
    var again by remember { mutableStateOf(expired) }
    LaunchedEffect(account?.key, expired) { again = expired }
    LaunchedEffect(session.signIn.step) { if (session.signIn.step == SignInStep.SIGNED_IN && account?.expired == false) again = false }
    var asking by remember { mutableStateOf(tvAsksWho(session)) }
    Box(Modifier.fillMaxSize().background(Theme.reason)) {
        if (!asking) {
            if (account == null || again) TvSignIn(session, leave = if (account != null) ({ again = false }) else null)
            else TvHome(session, navigation, { shell, page -> TvProfile(shell, page) }) { session.send(SignInIntent.Reset); again = true }
        }
        AnimatedVisibility(asking, enter = EnterTransition.None, exit = fadeOut(Motion.change())) { TvFront(asking) { TvWho(session) { asking = false } } }
    }
}
