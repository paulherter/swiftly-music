package de.paulherter.swiftly.music.audio

import de.paulherter.swiftly.music.core.NowPart
import de.paulherter.swiftly.music.core.PcmFormat
import de.paulherter.swiftly.music.core.PcmReader
import de.paulherter.swiftly.music.core.PcmSink
import de.paulherter.swiftly.music.core.PlayState
import de.paulherter.swiftly.music.core.PlayerIntent
import de.paulherter.swiftly.music.core.PlayerVm
import de.paulherter.swiftly.music.core.PullStatus

/** The output as the core wants it: `MusicCore.playerVm(CoreSink(MusicAudioSink(context)), ...)`. */
class CoreSink(private val sink: MusicAudioSink) : PcmSink {
    override fun start(format: PcmFormat, reader: PcmReader) = sink.start(CoreSource(reader))
    override fun stop() = sink.stop()
    override fun setPlaying(playing: Boolean) = sink.setPlaying(playing)
    override fun flush() = sink.flush()
    override fun bufferedSeconds(): Double = sink.bufferedSeconds
}

private class CoreSource(private val reader: PcmReader) : PcmSource {
    override val epoch: Long get() = reader.epoch().toLong()
    override fun pull(maxFrames: Int): PcmBlock = reader.pullBytes(maxFrames.toUInt()).let {
        PcmBlock(it.samples, it.frames.toInt(), it.format.rate.toInt(), it.format.channels.toInt(), it.trackEpoch.toLong(),
                 it.status == PullStatus.DATA)
    }
}

/** The system's buttons as intents of the core's player. */
class CorePlayer(private val player: PlayerVm) : PlayerPort {
    override fun play() = player.send(PlayerIntent.Play)
    override fun pause() = player.send(PlayerIntent.Pause)
    override fun next() = player.send(PlayerIntent.Next)
    override fun previous() = player.send(PlayerIntent.Previous)
    override fun stop() = player.send(PlayerIntent.Stop)
    override fun seek(seconds: Double) = player.send(PlayerIntent.Seek(seconds))
    override fun toggleFavourite() = player.send(PlayerIntent.ToggleFavourite)
    override fun interruptionBegan() = player.send(PlayerIntent.InterruptionBegan)
    override fun interruptionEnded(resume: Boolean) = player.send(PlayerIntent.InterruptionEnded(resume))
    override fun outputLost() = player.send(PlayerIntent.OutputLost)
}

/** The card of the player's `now` part, for [MusicPlaybackHost.show]; null when nothing is loaded. */
fun PlayerVm.card(now: NowPart = now()): NowCard? {
    val id = now.trackId ?: return null
    val position = now.anchor.pos + now.anchor.rate * (monoNow() - now.anchor.monoAt)
    return NowCard(id, now.title, now.artist, now.album, now.duration, position.coerceAtLeast(0.0), now.playing,
                   waiting = now.playing && now.state is PlayState.Buffering, favourite = now.favourite)
}
