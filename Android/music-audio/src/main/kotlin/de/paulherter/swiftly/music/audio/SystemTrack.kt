package de.paulherter.swiftly.music.audio

import android.content.Context
import android.media.AudioAttributes
import android.media.AudioDeviceInfo
import android.media.AudioFormat
import android.media.AudioManager
import android.media.AudioMixerAttributes
import android.media.AudioTimestamp
import android.media.AudioTrack
import android.os.Build
import android.util.Log
import androidx.annotation.RequiresApi
import java.nio.ByteBuffer

/** Opens [Track]s on the system's `AudioTrack`: 32 bit float at the file's rate, about half a second of buffer. */
internal class SystemTracks(context: Context) {
    private val manager = context.getSystemService(Context.AUDIO_SERVICE) as AudioManager
    private var preferred: AudioDeviceInfo? = null

    fun open(plan: TrackPlan): Track? {
        val mask = mask(plan.channels) ?: return null
        val least = AudioTrack.getMinBufferSize(plan.rate, mask, AudioFormat.ENCODING_PCM_FLOAT)
        if (least <= 0) return null
        if (Build.VERSION.SDK_INT >= 34) preferRate(plan.rate)
        val track = runCatching {
            AudioTrack.Builder()
                .setAudioAttributes(ATTRIBUTES)
                .setAudioFormat(AudioFormat.Builder().setEncoding(AudioFormat.ENCODING_PCM_FLOAT)
                    .setSampleRate(plan.rate).setChannelMask(mask).build())
                .setTransferMode(AudioTrack.MODE_STREAM)
                .setBufferSizeInBytes(maxOf(least * 2, plan.rate / 2 * plan.frameBytes))
                .build()
        }.onFailure { Log.w(TAG, "no track for $plan: ${it.message}") }.getOrNull() ?: return null
        if (track.state != AudioTrack.STATE_INITIALIZED) { track.release(); return null }
        // By default a track sounds only when its whole buffer is full.
        if (Build.VERSION.SDK_INT >= 31) runCatching { track.setStartThresholdInFrames(plan.rate / 10) }
        return SystemTrack(track)
    }

    /**
     * **A USB DAC at the rate of the file.** Everything else plays at the phone's own rate and the system converts. With the
     * system's ordinary mixer behaviour, so the volume keys go on working (a bit-perfect mixer would play at full level).
     */
    @RequiresApi(34)
    private fun preferRate(rate: Int) {
        val device = manager.getDevices(AudioManager.GET_DEVICES_OUTPUTS).firstOrNull {
            it.type == AudioDeviceInfo.TYPE_USB_DEVICE || it.type == AudioDeviceInfo.TYPE_USB_HEADSET
        }
        if (device == null) { preferred = null; return }
        runCatching {
            val fit = manager.getSupportedMixerAttributes(device).firstOrNull {
                it.format.sampleRate == rate && it.mixerBehavior == AudioMixerAttributes.MIXER_BEHAVIOR_DEFAULT
            }
            if (fit != null) { manager.setPreferredMixerAttributes(ATTRIBUTES, device, fit); preferred = device }
            else dropPreference()
        }.onFailure { Log.w(TAG, "mixer rate $rate: ${it.message}") }
    }

    /** Other apps get the mixer back as it was. */
    fun dropPreference() {
        val device = preferred ?: return
        preferred = null
        if (Build.VERSION.SDK_INT >= 34) runCatching { manager.clearPreferredMixerAttributes(ATTRIBUTES, device) }
    }

    companion object {
        const val TAG = "SwiftlyMusic"

        val ATTRIBUTES: AudioAttributes = AudioAttributes.Builder()
            .setUsage(AudioAttributes.USAGE_MEDIA).setContentType(AudioAttributes.CONTENT_TYPE_MUSIC).build()

        fun mask(channels: Int): Int? = when (channels) {
            1 -> AudioFormat.CHANNEL_OUT_MONO
            2 -> AudioFormat.CHANNEL_OUT_STEREO
            3 -> AudioFormat.CHANNEL_OUT_STEREO or AudioFormat.CHANNEL_OUT_FRONT_CENTER
            4 -> AudioFormat.CHANNEL_OUT_QUAD
            5 -> AudioFormat.CHANNEL_OUT_QUAD or AudioFormat.CHANNEL_OUT_FRONT_CENTER
            6 -> AudioFormat.CHANNEL_OUT_5POINT1
            7 -> AudioFormat.CHANNEL_OUT_5POINT1 or AudioFormat.CHANNEL_OUT_BACK_CENTER
            8 -> AudioFormat.CHANNEL_OUT_7POINT1_SURROUND
            else -> null
        }
    }
}

/** An `AudioTrack` whose calls never throw: a dead track says so with the next `write`. */
private class SystemTrack(private val track: AudioTrack) : Track {
    private val time = AudioTimestamp()

    override fun write(data: ByteArray, from: Int, size: Int): Int =
        runCatching { track.write(ByteBuffer.wrap(data, from, size), size, AudioTrack.WRITE_NON_BLOCKING) }
            .getOrDefault(AudioTrack.ERROR_INVALID_OPERATION)

    override fun play() { runCatching { track.play() } }
    override fun pause() { runCatching { track.pause() } }
    override fun flush() { runCatching { track.flush() } }
    override fun stop() { runCatching { track.stop() } }
    override fun release() { runCatching { track.release() } }
    override fun volume(volume: Float) { runCatching { track.setVolume(volume) } }
    override fun head(): Int = runCatching { track.playbackHeadPosition }.getOrDefault(0)
    override fun stamp(): Pair<Long, Long>? =
        runCatching { if (track.getTimestamp(time)) time.framePosition to time.nanoTime else null }.getOrNull()
}
