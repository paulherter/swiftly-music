package de.paulherter.swiftly.music.tv

import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.FiniteAnimationSpec
import androidx.compose.animation.core.spring
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.Stable
import androidx.compose.runtime.compositionLocalOf
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.geometry.Rect
import de.paulherter.swiftly.music.Navigation
import de.paulherter.swiftly.shared.Motion
import de.paulherter.swiftly.shared.motionReduced

/**
 * **Whether the big player stands over the pages** (`MusicTVDoor`), and how far it is on its way. The large cover comes out of the small one in
 * the pill and goes back into it; with less motion it only fades. A press on the way turns it round where it is.
 */
@Stable
internal class TvDoor(private val navigation: Navigation) {
    /** 0: the cover is in the pill, 1: the player stands. */
    val travel = Animatable(0f)
    val isOpen: Boolean get() = navigation.playerOpen
    /** Drawn on until its cover is back in the pill, but then out of the remote's reach. */
    val stands: Boolean by derivedStateOf { navigation.playerOpen || travel.value > 0f }
    /** Nothing travels: the pill keeps its cover while the player fades. */
    var still by mutableStateOf(false)
        internal set
    /** The pill's cover is the big one now. */
    val takesCover: Boolean by derivedStateOf { navigation.playerOpen || !still && travel.value > 0f }
    /** Where the pill's small cover is, in the root's pixels; null: no pill. */
    var pill: Rect? by mutableStateOf(null)
        private set
    /** The pill this place was measured at: the bar's and a page's own can both be there. */
    var owner: Any? by mutableStateOf(null)
        private set

    /** The way between two places of the large cover (`motion.backdrop`); a spring, so a turn on the way keeps its speed. */
    fun motion(still: Boolean): FiniteAnimationSpec<Float> = if (still) Motion.change() else spring(1f, BACKDROP, NEAR)

    fun own(pill: Any, place: Rect?) { owner = pill; if (place != null) this.pill = place }
    fun moved(pill: Any, place: Rect) { if (owner === pill) this.pill = place }
    fun gone(pill: Any) { if (owner === pill) { owner = null; this.pill = null } }
}

/** The stiffness of a spring with the token's response of 0.4 s. */
private const val BACKDROP = 246.7f
/** Half a point of the largest way counts as arrived. */
private const val NEAR = 0.0005f

internal val LocalTvDoor = compositionLocalOf<TvDoor> { error("outside of the TV app") }

/** Moves the door with the navigation. */
@Composable
internal fun TvDoorMoves(door: TvDoor, navigation: Navigation) {
    val still = motionReduced()
    LaunchedEffect(still) { door.still = still }
    LaunchedEffect(door.isOpen) {
        navigation.playerArrived = false
        door.travel.animateTo(if (door.isOpen) 1f else 0f, door.motion(still))
        navigation.playerArrived = door.isOpen
    }
}
