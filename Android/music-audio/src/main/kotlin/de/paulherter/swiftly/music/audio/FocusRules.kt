package de.paulherter.swiftly.music.audio

/** What a change of the audio focus means for the player. Lowering the volume for an announcement is done by the system. */
class FocusRules {
    enum class Change { GAIN, LOSS, LOSS_SHORT, DUCK }
    enum class Act { PAUSE, INTERRUPT, RESUME }

    /** This app has the focus; without it, play asks for it first. */
    var held = false
        private set
    /** Paused by a call or the assistant; the music is to come back. */
    var interrupted = false
        private set

    fun granted() { held = true; interrupted = false }

    fun change(change: Change, playing: Boolean): Act? = when (change) {
        // Another app plays from now on: no return by itself.
        Change.LOSS -> { held = false; interrupted = false; if (playing) Act.PAUSE else null }
        // A call, the assistant: afterwards it goes on, if it was playing.
        Change.LOSS_SHORT -> { held = false; if (playing) { interrupted = true; Act.INTERRUPT } else null }
        Change.GAIN -> { held = true; if (interrupted) { interrupted = false; Act.RESUME } else null }
        Change.DUCK -> null
    }

    /** The person pressed pause or play during the interruption: their word counts. */
    fun userChose() { interrupted = false }

    fun abandoned() { held = false; interrupted = false }
}
