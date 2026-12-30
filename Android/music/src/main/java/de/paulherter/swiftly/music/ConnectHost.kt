package de.paulherter.swiftly.music

import androidx.compose.runtime.Stable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import de.paulherter.swiftly.music.core.ConnectIntent
import de.paulherter.swiftly.music.core.ConnectNotice
import de.paulherter.swiftly.music.core.ConnectSocket
import de.paulherter.swiftly.music.core.ConnectVm
import de.paulherter.swiftly.music.core.DeviceKind
import de.paulherter.swiftly.music.core.DevicesPart
import de.paulherter.swiftly.music.core.NowPart
import de.paulherter.swiftly.music.core.OutputPart
import de.paulherter.swiftly.music.core.OutputState
import de.paulherter.swiftly.music.core.OutputTarget
import de.paulherter.swiftly.music.core.PlayState
import de.paulherter.swiftly.music.core.PlayerIntent
import de.paulherter.swiftly.music.core.QueuePart
import de.paulherter.swiftly.music.core.RemoteControl
import de.paulherter.swiftly.music.core.RemotePart
import de.paulherter.swiftly.music.core.RemotePhase
import de.paulherter.swiftly.music.core.Repeat
import de.paulherter.swiftly.music.core.ownHeadersFor
import de.paulherter.swiftly.music.core.partConnectDevices
import de.paulherter.swiftly.music.core.partConnectNotice
import de.paulherter.swiftly.music.core.partConnectOutput
import de.paulherter.swiftly.music.core.partConnectRemote
import de.paulherter.swiftly.shared.Glyph
import okhttp3.OkHttpClient
import okhttp3.Request
import okhttp3.Response
import okhttp3.WebSocket
import okhttp3.WebSocketListener
import kotlin.math.roundToInt

/** The line to the server the core talks to other devices over (iOS `URLSessionConnectSocket`). */
class AndroidConnectSocket : ConnectSocket {
    // Another server gets neither the sign-in nor the own headers: a redirect ends the line.
    private val http = OkHttpClient.Builder().followRedirects(false).followSslRedirects(false).build()
    private var line: WebSocket? = null
    /** Bound right after the view model exists. */
    @Volatile var vm: ConnectVm? = null

    override fun connectTo(url: String) {
        val request = try {
            // OkHttp takes ws(s) addresses as they are.
            Request.Builder().url(url).apply { for (header in ownHeadersFor(url)) header(header.name, header.value) }.build()
        } catch (e: IllegalArgumentException) {
            vm?.socketLost()
            return
        }
        synchronized(this) {
            line?.cancel()
            line = http.newWebSocket(request, object : WebSocketListener() {
                override fun onMessage(webSocket: WebSocket, text: String) { if (stands(webSocket)) vm?.socketMessage(text) }
                override fun onClosing(webSocket: WebSocket, code: Int, reason: String) { webSocket.close(code, null); lost(webSocket) }
                override fun onFailure(webSocket: WebSocket, t: Throwable, response: Response?) = lost(webSocket)
            })
        }
    }

    override fun hangUp() = synchronized(this) { line?.close(GOING_AWAY, null); line = null }
    override fun send(text: String) { synchronized(this) { line }?.send(text) }

    private fun stands(socket: WebSocket): Boolean = synchronized(this) { line === socket }

    private fun lost(socket: WebSocket) {
        synchronized(this) { if (line !== socket) return; line = null }
        vm?.socketLost()
    }

    private companion object { const val GOING_AWAY = 1001 }
}

/** What Connect shows: the other devices, where the sound comes out, what another device plays. */
@Stable
class ConnectModel(private val vm: ConnectVm) {
    var devices: DevicesPart by mutableStateOf(vm.devices())
        private set
    var output: OutputPart by mutableStateOf(vm.output())
        private set
    var remote: RemotePart? by mutableStateOf(vm.remote())
        private set
    var notice: ConnectNotice? by mutableStateOf(vm.notice())
        private set

    /** How often the server told its devices; 0: it has not answered yet. */
    var answers by mutableIntStateOf(0)
        private set

    fun send(intent: ConnectIntent) = vm.send(intent)

    /** A Sonos speaker came or went; the core asks it for the groups. */
    fun sonosFound(host: String, port: UShort, name: String) = vm.sonosFound(host, port, name)
    fun sonosLost(host: String, port: UShort) = vm.sonosLost(host, port)

    /** Where the other device's song stands, on the core's clock. */
    fun monoNow(): Double = vm.monoNow()

    internal suspend fun keepCurrent() = follow(vm::changed) { parts ->
        if (parts has partConnectDevices()) { devices = off { vm.devices() }; answers++ }
        if (parts has partConnectOutput()) output = off { vm.output() }
        if (parts has partConnectRemote()) remote = off { vm.remote() }
        if (parts has partConnectNotice()) notice = off { vm.notice() }
    }
}

/** Another device plays and says what: its song and its buttons take the place of this device's. */
val MusicSession.remote: RemotePart? get() = connect.remote?.takeIf { it.song != null }

/** The Sonos group this device's queue plays on: the player keeps song and buttons, only the sound is there. */
val MusicSession.sonos: OutputState.Sonos? get() = connect.output.state as? OutputState.Sonos

/** The name of what carries the sound, when it is not this device. */
val MusicSession.playsOn: String? get() = remote?.device ?: sonos?.name

/** Its icon, null while the sound is here. */
internal val MusicSession.playsOnGlyph: Glyph? get() = remote?.kind?.glyph ?: Glyph.Speaker.takeIf { sonos != null }

internal val DeviceKind.glyph: Glyph
    get() = when (this) {
        DeviceKind.PHONE -> Glyph.Phone
        DeviceKind.TABLET -> Glyph.Tablet
        DeviceKind.TV -> Glyph.Tv
        DeviceKind.COMPUTER, DeviceKind.UNKNOWN -> Glyph.Computer
    }

/** The volume over there, 0 to 1; null when it is not known. */
val MusicSession.volumeThere: Double? get() = if (sonos != null) connect.output.volume?.let { it / 100.0 } else remote?.volume

fun MusicSession.setVolumeThere(to: Double) =
    connect.send(if (sonos != null) ConnectIntent.SonosVolume((to * 100).roundToInt()) else ConnectIntent.Remote(RemoteControl.SetVolume(to)))

/** What the players show: the song of this device, or of the one the music plays on. */
val MusicSession.shown: NowPart
    get() {
        val remote = remote ?: return now
        val song = remote.song
        return NowPart(
            entry = null, trackId = song?.trackId, albumId = song?.albumId, artistId = song?.artists?.firstOrNull()?.id, title = song?.title.orEmpty(), artist = song?.artist, album = song?.album,
            cover = song?.cover, tintKey = null, tint = null, duration = song?.duration, anchor = remote.anchor, state = if (remote.phase == RemotePhase.PLAYING) PlayState.Playing else PlayState.Paused,
            playing = remote.phase == RemotePhase.PLAYING, loadingVisible = false, favourite = song?.favourite == true, repeat = remote.repeat, shuffle = remote.shuffle, step = null,
            output = OutputTarget.Remote(remote.session, remote.device), artists = song?.artists.orEmpty(), error = null, notice = null, download = null, quality = null, context = null)
    }

/** The queue beside [shown]: another device's songs are not known here, its shuffle and repeat are. */
val MusicSession.shownQueue: QueuePart get() = remote?.let(::queueElsewhere) ?: queue

internal fun queueElsewhere(remote: RemotePart) = QueuePart(rows = emptyList(), current = null, repeat = remote.repeat, shuffle = remote.shuffle, undoTitle = null, undoCount = 0u)

/** A button of the players: it goes to the device the music plays on. What only this device can do is not offered there. */
fun MusicSession.control(intent: PlayerIntent) {
    val remote = remote ?: return send(intent)
    val command = when (intent) {
        is PlayerIntent.Toggle -> RemoteControl.Toggle
        is PlayerIntent.Next -> RemoteControl.Next
        is PlayerIntent.Previous -> RemoteControl.Previous
        is PlayerIntent.Seek -> RemoteControl.Seek(intent.seconds)
        is PlayerIntent.SetShuffle -> RemoteControl.SetShuffle(intent.on)
        is PlayerIntent.CycleRepeat -> RemoteControl.SetRepeat(when (remote.repeat) { Repeat.OFF -> Repeat.ALL; Repeat.ALL -> Repeat.ONE; Repeat.ONE -> Repeat.OFF })
        // Let go of it: it plays on.
        is PlayerIntent.Stop -> return connect.send(ConnectIntent.Release)
        is PlayerIntent.ToggleFavourite -> return connect.send(ConnectIntent.ToggleRemoteFavourite)
        else -> return
    }
    connect.send(ConnectIntent.Remote(command))
}
