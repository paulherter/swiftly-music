package de.paulherter.swiftly.music

import android.Manifest
import android.content.Intent
import android.content.pm.PackageManager
import android.graphics.Color
import android.os.Build
import android.os.Bundle
import android.os.PowerManager
import androidx.activity.ComponentActivity
import androidx.activity.SystemBarStyle
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.ui.platform.LocalContext
import androidx.core.view.WindowCompat
import de.paulherter.swiftly.music.tv.TvActivity
import de.paulherter.swiftly.music.tv.isTv
import de.paulherter.swiftly.shared.ProvideSwiftlyDesignEnvironment

class MainActivity : ComponentActivity() {
    private lateinit var session: MusicSession

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        // Opened on a TV by something else than its launcher: that window is another one.
        if (isTv) {
            startActivity(Intent(intent).setClass(this, TvActivity::class.java))
            finish()
            return
        }
        // The app is dark everywhere: light clock, battery and gesture line, no scrim behind them.
        enableEdgeToEdge(SystemBarStyle.dark(Color.TRANSPARENT), SystemBarStyle.dark(Color.TRANSPARENT))
        if (Build.VERSION.SDK_INT >= 29) window.isNavigationBarContrastEnforced = false
        WindowCompat.getInsetsController(window, window.decorView).isAppearanceLightNavigationBars = false
        MusicProof.read(intent)
        session = (application as MusicApplication).session
        session.looks.endSeasonIfOver()
        take(intent)
        setContent {
            ProvideSwiftlyDesignEnvironment {
                AskForCard(session)
                CompositionLocalProvider(LocalSongRuns provides { session.shown.playing }) { LookTones(session.looks) { MusicParts { MusicRoot(session) } } }
            }
        }
    }

    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        take(intent)
    }

    override fun onStart() { super.onStart(); session.iconMoment.onStarted(); session.front(true) }
    override fun onStop() {
        session.front(false)
        session.iconMoment.onStopped(isChangingConfigurations, getSystemService(PowerManager::class.java)?.isInteractive != false)
        session.leftScreen()
        super.onStop()
    }

    /** Every way out to another app runs through here: the launcher's icon must not change then (`IconSwitchMoment`). */
    @Suppress("DEPRECATION")
    override fun startActivityForResult(intent: Intent, requestCode: Int, options: Bundle?) {
        if (::session.isInitialized && intent.component?.packageName != packageName) session.iconMoment.onSentAway()
        super.startActivityForResult(intent, requestCode, options)
    }

    private fun take(intent: Intent?) { if (intent?.action == OpenPlayer) session.playerRequested = true }

    companion object {
        /** The card on the lock screen or in the notification shade was tapped. */
        const val OpenPlayer = "de.paulherter.swiftly.music.PLAYER"
    }
}

/** The song in the notification shade needs a permission since Android 13: asked when the first song plays. The system asks at most twice. */
@Composable
private fun AskForCard(session: MusicSession) {
    if (Build.VERSION.SDK_INT < 33 || MusicProof.runs) return
    val context = LocalContext.current
    val ask = rememberLauncherForActivityResult(ActivityResultContracts.RequestPermission()) { }
    LaunchedEffect(session.now.playing) {
        if (session.now.playing && context.checkSelfPermission(Manifest.permission.POST_NOTIFICATIONS) != PackageManager.PERMISSION_GRANTED) {
            ask.launch(Manifest.permission.POST_NOTIFICATIONS)
        }
    }
}
