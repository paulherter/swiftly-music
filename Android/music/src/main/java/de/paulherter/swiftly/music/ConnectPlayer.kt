package de.paulherter.swiftly.music

import de.paulherter.swiftly.music.audio.CorePlayer
import de.paulherter.swiftly.music.audio.NowCard
import de.paulherter.swiftly.music.audio.PlayerPort
import de.paulherter.swiftly.music.audio.card
import de.paulherter.swiftly.music.core.ConnectIntent
import de.paulherter.swiftly.music.core.PlayerIntent
import de.paulherter.swiftly.music.core.RemoteControl

/** The system's buttons: they go to the device the music plays on, like the ones in the app. Calls and pulled headphones only concern the sound here. */
internal class ConnectPlayer(private val session: MusicSession) : PlayerPort by CorePlayer(session.player) {
    override fun play() = to(RemoteControl.Play, PlayerIntent.Play)
    override fun pause() = to(RemoteControl.Pause, PlayerIntent.Pause)
    override fun next() = session.control(PlayerIntent.Next)
    override fun previous() = session.control(PlayerIntent.Previous)
    override fun stop() = session.control(PlayerIntent.Stop)
    override fun seek(seconds: Double) = session.control(PlayerIntent.Seek(seconds))
    override fun toggleFavourite() = session.control(PlayerIntent.ToggleFavourite)
    override fun setVolume(volume: Double) = session.setVolumeThere(volume)

    private fun to(there: RemoteControl, here: PlayerIntent) = if (session.remote != null) session.connect.send(ConnectIntent.Remote(there)) else session.send(here)
}

/** The song for the lock screen and the notification: of this device, or of the one the music plays on. */
internal fun MusicSession.nowCard(): NowCard? {
    // Sonos: the song is this device's, the sound is not, and the speaker needs this app for what comes next.
    val remote = remote ?: return player.card(now).let { if (sonos != null) it?.copy(elsewhere = true, led = true, volume = volumeThere) else it }
    val part = shown
    return NowCard(part.trackId ?: return null, part.title, part.artist, part.album, part.duration, position(part), part.playing, favourite = part.favourite, elsewhere = true, volume = remote.volume)
}
