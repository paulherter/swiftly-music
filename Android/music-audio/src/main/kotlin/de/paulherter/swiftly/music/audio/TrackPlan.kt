package de.paulherter.swiftly.music.audio

/** How a file is handed to the system. Two songs with the same plan play on one track without a gap. */
data class TrackPlan(
    /** Frames per second of the track: the file's own rate, up to what an `AudioTrack` takes. */
    val rate: Int,
    val channels: Int,
    /** Every how many-th frame of the file is kept (after a low pass); 1 for all rates up to 192 kHz. */
    val keepEvery: Int,
    /** Channels of the file. */
    val sourceChannels: Int,
) {
    val frameBytes: Int get() = channels * 4

    companion object {
        /** The highest rate an `AudioTrack` accepts. */
        const val MAX_RATE = 192_000

        /**
         * The system converts to the rate of the output and folds surround to what is connected (headphones, TV, receiver);
         * only what a track cannot take is changed here: too high a rate, more than eight channels. `stereoOnly` after a device
         * has refused a surround track.
         */
        fun of(rate: Int, channels: Int, stereoOnly: Boolean = false): TrackPlan {
            var keepEvery = 1
            while (rate / keepEvery > MAX_RATE) keepEvery++
            val out = if (channels > 8 || channels > 2 && stereoOnly) 2 else channels.coerceAtLeast(1)
            return TrackPlan(rate / keepEvery, out, keepEvery, channels.coerceAtLeast(1))
        }
    }
}
