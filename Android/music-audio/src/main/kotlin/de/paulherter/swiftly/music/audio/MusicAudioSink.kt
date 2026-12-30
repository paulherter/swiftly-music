package de.paulherter.swiftly.music.audio

import android.content.Context
import android.os.Process
import java.util.concurrent.LinkedBlockingQueue
import java.util.concurrent.TimeUnit

/**
 * The output of the music engine on Android: a thread that feeds an `AudioTrack` ([SinkLoop] decides, [SystemTracks] opens).
 * The core sees it through `CoreSink`. `muted` keeps scripted runs silent while the time runs as usual.
 */
class MusicAudioSink(context: Context, private val muted: Boolean = false, onState: (OutputState) -> Unit = {}) {
    private val commands = LinkedBlockingQueue<Any>()
    private val tracks = SystemTracks(context.applicationContext)
    private val loop = SinkLoop(tracks::open) { state ->
        if (state == OutputState.IDLE) tracks.dropPreference()
        onState(state)
    }

    private val thread = Thread(::feed, "music-audio-out").apply { isDaemon = true }

    init {
        if (muted) commands.put(SinkLoop.Command.Volume(0f))
        thread.start()
    }

    /** Linear amplitude of this app, 0 to 1; the volume keys act on top of it. */
    fun setVolume(volume: Float) { if (!muted) commands.put(SinkLoop.Command.Volume(volume.coerceIn(0f, 1f))) }

    fun start(source: PcmSource) = commands.put(SinkLoop.Command.Start(source))
    fun stop() = commands.put(SinkLoop.Command.Stop)
    fun setPlaying(playing: Boolean) = commands.put(SinkLoop.Command.Playing(playing))
    fun flush() = commands.put(SinkLoop.Command.Flush)
    val bufferedSeconds: Double get() = loop.bufferedSeconds

    /** Ends the thread and gives the output back. */
    fun close() = commands.put(QUIT)

    private fun feed() {
        Process.setThreadPriority(Process.THREAD_PRIORITY_AUDIO)
        var wait = Long.MAX_VALUE
        while (true) {
            var command = if (wait == Long.MAX_VALUE) commands.take() else commands.poll(wait, TimeUnit.MILLISECONDS)
            while (command != null) {
                if (command === QUIT) { loop.release(); tracks.dropPreference(); return }
                loop.handle(command as SinkLoop.Command, System.nanoTime())
                command = commands.poll()
            }
            wait = loop.step(System.nanoTime())
        }
    }

    private companion object { val QUIT = Any() }
}
