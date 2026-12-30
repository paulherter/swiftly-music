package de.paulherter.swiftly.music.audio

/** What a pull found, with samples as little-endian floats. */
class PcmBlock(val samples: ByteArray, val frames: Int, val rate: Int, val channels: Int, val epoch: Long, val hasData: Boolean)

/** The engine's end of the stream. */
interface PcmSource {
    /** Rises with every load, seek and stop. */
    val epoch: Long
    fun pull(maxFrames: Int): PcmBlock
}

/** The part of an `AudioTrack` the loop needs; every call may come after the track has died. */
interface Track {
    /** Bytes taken without waiting, or a negative error. */
    fun write(data: ByteArray, from: Int, size: Int): Int
    fun play()
    fun pause()
    fun flush()
    /** Plays what is written, however little it is, and ends. */
    fun stop()
    fun release()
    fun volume(volume: Float)
    /** The playback head as the system counts it. */
    fun head(): Int
    /** Frame and time of the last frame known to be heard, or null. */
    fun stamp(): Pair<Long, Long>?
}

enum class OutputState { IDLE, RUNNING, FAILED }

/**
 * The output between the engine and an `AudioTrack`: everything it decides, without a thread, a clock or Android, so that
 * the tests can run it. [MusicAudioSink] calls [handle] and [step] on its own thread.
 */
class SinkLoop(
    /** A track for this plan, or null when the system refuses. */
    private val open: (TrackPlan) -> Track?,
    private val onState: (OutputState) -> Unit = {},
) {
    sealed interface Command {
        class Start(val source: PcmSource) : Command
        data object Stop : Command
        class Playing(val playing: Boolean) : Command
        data object Flush : Command
        class Volume(val volume: Float) : Command
    }

    private var source: PcmSource? = null
    private var epoch = 0L
    private var want = false
    private var volume = 1f
    private var state = OutputState.IDLE

    private var plan: TrackPlan? = null
    private var sourceRate = 0
    private var shaping: Shaping? = null
    private var track: Track? = null
    private var running = false
    private var stereoOnly = false
    private var clock = PlayedClock(1)
    private var replay = Replay(4)
    /** Frames written since the count began. */
    private var written = 0L

    /** Shaped samples the track had no room for. */
    private var pending = ByteArray(0)
    private var pendingAt = 0
    /** First block of a song that needs another track: waits until the old one has played out. */
    private var held: PcmBlock? = null
    /** Everything of the running track is to be played out, then it ends. */
    private var draining = false
    /** When the track that was told to end has played out; 0 before `stop`. */
    private var drainedAt = 0L

    private var nextStamp = 0L
    private var quietSince = -1L
    private var failures = 0
    private var retryAt = 0L

    /** Seconds between the last pull and the ear. Read by the engine's threads. */
    @Volatile var bufferedSeconds = 0.0
        private set

    private val active: Boolean get() = want && (source != null || draining || waiting())

    private fun waiting() = pendingAt < pending.size || held != null

    fun handle(command: Command, now: Long) {
        when (command) {
            is Command.Start -> {
                // The end of the song before may still be playing; the new one follows it.
                if (!draining) wipe()
                epoch = command.source.epoch
                source = command.source
            }
            Command.Stop -> {
                val ended = source?.epoch == epoch
                source = null
                // Everything was handed over and nothing newer was asked for: play it out. A real stop raised the epoch: cut.
                if (ended && want && (waiting() || written > heard(now))) {
                    if (held == null) { append(shaping?.finish() ?: ByteArray(0)); beginDrain() }
                } else wipe()
            }
            is Command.Playing -> {
                want = command.playing
                if (!want) {
                    if (source == null) wipe()
                    // At once silent; the track keeps what it holds.
                    else if (drainedAt != 0L) rebuild(now, failed = false) // A track that was told to end cannot be held.
                    else if (running) { measure(now); track?.pause(); running = false; clock.forgetStamp() }
                } else quietSince = -1
            }
            Command.Flush -> source?.epoch?.let { if (it != epoch) { wipe(); epoch = it } }
            is Command.Volume -> { volume = command.volume; track?.volume(volume) }
        }
        publish(now)
    }

    /** One turn at `now` (nanoseconds); returns the milliseconds until the next. */
    fun step(now: Long): Long {
        if (!active) return rest(now)
        quietSince = -1
        measure(now)
        fill(now)
        run(now)
        finishDrain(now)
        publish(now)
        return PUMP_MS
    }

    fun release() { track?.release(); track = null; running = false }

    // ---- parts of a turn

    /** Starts the track once it holds something, and again after a pause. */
    private fun run(now: Long) {
        val track = track ?: return
        if (running || written == 0L || drainedAt != 0L) return
        track.play()
        running = true
        clock.forgetStamp()
        nextStamp = now
    }

    private fun fill(now: Long) {
        while (true) {
            if (!push(now)) return
            if (draining) return
            held?.let { block -> held = null; adopt(block); if (!push(now)) return }
            // Without a track one block is enough.
            if (now < retryAt && track == null) return
            val source = source ?: return
            val block = source.pull(PULL_FRAMES)
            if (!block.hasData || block.frames == 0) return
            if (block.epoch < epoch) continue
            if (block.epoch > epoch) { wipe(); epoch = block.epoch }
            val next = TrackPlan.of(block.rate, block.channels, stereoOnly)
            val current = plan
            when {
                current == null -> adopt(block)
                // Nothing is on its way: another plan for the same file (surround is tried again after a rest) costs no gap.
                next != current && written == 0L && pendingAt >= pending.size -> adopt(block)
                block.rate == sourceRate && block.channels == current.sourceChannels -> append(shaping!!.process(block.samples))
                else -> { held = block; append(shaping?.finish() ?: ByteArray(0)); beginDrain() }
            }
        }
    }

    /** A new count for a new track; the old one has played out or there was none. */
    private fun adopt(block: PcmBlock) {
        release()
        val next = TrackPlan.of(block.rate, block.channels, stereoOnly)
        plan = next
        sourceRate = block.rate
        shaping = Shaping(next)
        clock = PlayedClock(next.rate)
        replay = Replay(next.frameBytes)
        written = 0
        pending = shaping!!.process(block.samples); pendingAt = 0
    }

    private fun append(samples: ByteArray) {
        if (samples.isEmpty()) return
        pending = if (pendingAt >= pending.size) samples else pending.copyOfRange(pendingAt, pending.size) + samples
        pendingAt = 0
    }

    /** Writes what is pending; true when nothing is left. */
    private fun push(now: Long): Boolean {
        if (pendingAt >= pending.size) return true
        // Opening can change the plan.
        val track = track ?: openTrack(now) ?: return false
        val plan = plan ?: return true
        val taken = track.write(pending, pendingAt, pending.size - pendingAt)
        if (taken < 0) { rebuild(now, failed = true); return false }
        // The system takes whole frames.
        replay.wrote(written, pending, pendingAt, taken)
        written += taken / plan.frameBytes
        pendingAt += taken
        return pendingAt >= pending.size
    }

    private fun openTrack(now: Long): Track? {
        val plan = plan ?: return null
        if (now < retryAt) return null
        var opened = open(plan)
        if (opened == null && plan.channels > 2) {
            // Only when stereo opens at once was surround the reason; otherwise the output is busy or gone.
            opened = open(TrackPlan.of(sourceRate, plan.sourceChannels, stereoOnly = true))
            if (opened != null) foldFromNowOn(plan)
        }
        if (opened == null) {
            failures++
            retryAt = now + BACKOFF_NS * failures.coerceAtMost(8)
            report(OutputState.FAILED)
            return null
        }
        opened.volume(volume)
        track = opened
        report(OutputState.RUNNING)
        return opened
    }

    /**
     * The system has no surround track: what is pending is folded once, everything after it by the new plan. (6.1 is already in
     * the track's order here, so its back channels swap sides for this one block.)
     */
    private fun foldFromNowOn(old: TrackPlan) {
        stereoOnly = true
        val next = TrackPlan.of(sourceRate, old.sourceChannels, stereoOnly = true)
        val order = Shaping(TrackPlan(old.rate, 2, 1, old.channels))
        val rest = order.process(pending.copyOfRange(pendingAt, pending.size))
        plan = next
        shaping = Shaping(next)
        replay = Replay(next.frameBytes)
        clock = PlayedClock(next.rate)
        written = 0
        pending = rest; pendingAt = 0
    }

    /** The track is gone or useless: the next one goes on with what was not heard. */
    private fun rebuild(now: Long, failed: Boolean) {
        if (drainedAt == 0L) track?.let { clock.onHead(it.head()) }
        val rest = replay.rest(heard(now))
        pending = rest + pending.copyOfRange(pendingAt.coerceAtMost(pending.size), pending.size); pendingAt = 0
        release()
        replay.clear(); clock.reset(); written = 0
        drainedAt = 0
        if (failed) {
            failures++
            if (failures > 1) { retryAt = now + BACKOFF_NS * failures.coerceAtMost(8); report(OutputState.FAILED) }
        }
    }

    private fun beginDrain() { draining = true; drainedAt = 0 }

    private fun finishDrain(now: Long) {
        if (!draining || pendingAt < pending.size) return
        val rate = plan?.rate ?: 1
        if (drainedAt == 0L) {
            // After `stop` the head reads 0: the end is reckoned from here. `stop` also starts a track that never filled up.
            val left = (written - heard(now)).coerceAtLeast(0)
            track?.stop()
            drainedAt = now + left * 1_000_000_000L / rate + DRAIN_MARGIN_NS
        }
        if (now < drainedAt) return
        draining = false; drainedAt = 0
        track?.flush(); running = false
        replay.clear(); clock.reset(); written = 0
        // The same track serves the next song unless that needs another (`held`, see `fill`).
    }

    private fun rest(now: Long): Long {
        publish(now)
        if (quietSince < 0) quietSince = now
        val quiet = now - quietSince
        if (quiet < REST_NS) return ((REST_NS - quiet) / 1_000_000).coerceAtLeast(1)
        if (track != null) { rebuild(now, failed = false) }
        failures = 0; retryAt = 0
        // The next output may take surround.
        stereoOnly = false
        report(OutputState.IDLE)
        return Long.MAX_VALUE
    }

    /** Drops everything that has not been heard. */
    private fun wipe() {
        pending = ByteArray(0); pendingAt = 0
        held = null
        draining = false; drainedAt = 0
        shaping?.reset()
        // `flush` works on a paused or stopped track only.
        track?.let { it.pause(); it.flush() }
        running = false
        replay.clear(); clock.reset(); written = 0
    }

    // ---- time

    private fun measure(now: Long) {
        val track = track ?: return
        if (!running || drainedAt != 0L) return
        clock.onHead(track.head())
        if (now >= nextStamp) {
            track.stamp()?.let { (frames, nanos) -> clock.onStamp(frames, nanos) }
            // Asking is not free: often until the first answer, then twice a second.
            nextStamp = now + if (clock.hasStamp) 500_000_000L else 20_000_000L
        }
        val heard = clock.heard(now)
        replay.heard(heard)
        if (heard > (plan?.rate ?: 1)) failures = 0
    }

    private fun heard(now: Long): Long {
        if (drainedAt == 0L) return clock.heard(now)
        val left = (drainedAt - DRAIN_MARGIN_NS - now).coerceAtLeast(0)
        return written - left * (plan?.rate ?: 1) / 1_000_000_000L
    }

    private fun publish(now: Long) {
        val plan = plan
        if (plan == null) { bufferedSeconds = 0.0; return }
        val inTrack = (written - heard(now)).coerceAtLeast(0).toDouble() / plan.rate
        val before = (pending.size - pendingAt).coerceAtLeast(0).toDouble() / plan.frameBytes / plan.rate
        bufferedSeconds = inTrack + before + (held?.let { it.frames.toDouble() / it.rate } ?: 0.0)
    }

    private fun report(next: OutputState) { if (state != next) { state = next; onState(next) } }

    companion object {
        const val PULL_FRAMES = 4096
        const val PUMP_MS = 10L
        private const val BACKOFF_NS = 250_000_000L
        private const val DRAIN_MARGIN_NS = 150_000_000L
        /** After this long without sound the track is released, so that the output can sleep. */
        const val REST_NS = 10_000_000_000L
    }
}
