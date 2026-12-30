package de.paulherter.swiftly.music

import android.util.Log
import androidx.compose.animation.animateColorAsState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.SideEffect
import androidx.compose.runtime.Stable
import androidx.compose.runtime.compositionLocalOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.graphics.Color
import de.paulherter.swiftly.design.parts.SwiftlyBackdropGlow
import de.paulherter.swiftly.music.core.LookAccentInfo
import de.paulherter.swiftly.music.core.LookEffectContext
import de.paulherter.swiftly.music.core.LookEffectPage
import de.paulherter.swiftly.music.core.LookInfo
import de.paulherter.swiftly.music.core.LookModelInterface
import de.paulherter.swiftly.music.core.LookPaletteInfo
import de.paulherter.swiftly.music.core.LookSelectionInfo
import de.paulherter.swiftly.music.core.lookBatBlock
import de.paulherter.swiftly.music.core.lookInfo
import de.paulherter.swiftly.music.core.lookPalette
import de.paulherter.swiftly.music.core.lookSeasonActive
import de.paulherter.swiftly.music.core.lookSeasonEffect
import de.paulherter.swiftly.shared.Motion
import de.paulherter.swiftly.shared.Theme
import de.paulherter.swiftly.shared.motionReduced
import de.paulherter.swiftly.shared.translated
import java.util.TimeZone

/** What the core knows of a look's season, as [Looks] asks it. */
open class LookSeason {
    /** Today is in the season of this look. */
    open fun active(id: String, now: Double, offset: Long): Boolean = lookSeasonActive(id, now, offset)
    open fun snow(id: String): Boolean = lookSeasonEffect(id) == "snow"
    /** Whether it snows on a root page now: the player's rule for its Start. */
    open fun snows(id: String, on: Boolean, now: Double, offset: Long): Boolean =
        lookBatBlock(LookEffectPage.HOME, LookEffectContext(lookId = id, now = now, switchOn = on, playing = false, reduceMotion = false, lowPower = false, foreground = true), offset) == null
}

/**
 * **The look the app draws with** (iOS `LookStore`): which looks there are, who may wear which and when a season's is given back is decided by
 * the core's [LookModelInterface]; here its answers become state. A look nobody may keep yet is only tried on, until the page with the looks
 * closes. [own]: this app's own support, which counts before what Swiftly Player passes on. Main thread only.
 */
@Stable
class Looks(private val model: LookModelInterface, private val info: (String) -> LookInfo = ::lookInfo,
            private val paletteOf: (LookSelectionInfo) -> LookPaletteInfo = ::lookPalette, private val season: LookSeason = LookSeason(),
            private val own: () -> Boolean = { false }, private val clock: () -> Long = System::currentTimeMillis) {
    private class Face(val shown: LookSelectionInfo, val palette: LookPaletteInfo, val worn: LookInfo, val icon: String?, val all: List<LookInfo>, val locked: Set<String>, val supporter: Boolean,
                       val effects: Boolean, val trying: Boolean, val snowy: Boolean, val snows: Boolean)

    // The support as it was last known counts from the first frame; the store and the player follow a moment later.
    private var face: Face by mutableStateOf(run { attempt { support(null) }; read() })

    // The first frame is already in the look's tones.
    init { Theme.applyTones(palette.accent.tones) }

    /** What is kept, also while another look is tried on. */
    val worn: LookInfo get() = face.worn
    /** The icon that belongs to what is worn; null is the app's own. */
    val wornIcon: String? get() = face.icon
    /** What the app shows: worn, or tried on. */
    val palette: LookPaletteInfo get() = face.palette
    val look: LookInfo get() = palette.look
    /** Every look there is to see today, the locked ones too. */
    val all: List<LookInfo> get() = face.all
    fun locked(look: LookInfo): Boolean = look.id in face.locked
    /** Whoever supports, here or in Swiftly Player on this device, wears every look and may choose the accent. */
    val supporter: Boolean get() = face.supporter
    /** What is shown goes back when the page closes. */
    val trying: Boolean get() = face.trying
    val iconFollows: Boolean get() = face.shown.usesLookIcon ?: true
    /** Today the look brings snow, so its switch is of use. */
    val snowy: Boolean get() = face.snowy
    val snowOn: Boolean get() = face.effects
    /** It snows on the root pages. */
    val snows: Boolean get() = face.snows

    /** The colours to choose from: the app's own and those of four looks, in the player's order. */
    val accents: List<LookAccentInfo> by lazy { Accents.map { paletteOf(LookSelectionInfo(ORIGINAL, it, null, null)).accent } }

    /** A look by its name, and how it looks when nothing was changed on it. */
    fun named(id: String): LookInfo = info(id)
    fun plainPalette(id: String): LookPaletteInfo = paletteOf(plain(id))
    fun inSeason(id: String): Boolean = season.active(id, seconds(), offset())

    /** The looks to choose from today: the original, and the season's in its season. */
    fun free(): List<LookInfo> = model.freeLooks(seconds(), offset()).map(info)

    /** Whether there is anything to choose: out of season there is only the original. */
    fun offered(): Boolean = free().size > 1 || worn.id != ORIGINAL

    /** The season's look is picked up with the first choice. */
    fun wear(look: LookInfo) = change { if (look.isGift && look.id !in model.owned()) model.claim(look.id) else model.choose(plain(look.id)) }

    /** A look of the strip: worn at once, or tried on where it is locked. The season's gift is picked up with it. */
    fun pick(look: LookInfo) = change {
        if (look.id == this.look.id) return@change
        if (look.isGift && look.id !in model.owned()) { endTry(); model.claim(look.id) } else put(plain(look.id))
    }

    /** `none`, `off` (the colour of the first cover) or `soft` (the look's own). */
    fun setGlow(glow: String) = change { put(face.shown.copy(glow = glow.takeIf { it != look.defaultGlow })) }
    fun setAccent(id: String) = change { put(face.shown.copy(accentId = id.takeIf { it != look.accent.id })) }
    fun setIcon(on: Boolean) = change { put(face.shown.copy(usesLookIcon = if (on) null else false)) }
    fun setSnow(on: Boolean) = change { model.setEffectsOn(on) }

    /** The page with the looks went away: what was only tried on goes with it. */
    fun closed() = change { endTry() }

    /** The support page opens: the look being tried on waits for the purchase. */
    fun waitForSupport() = change { if (model.isPreviewing()) model.keep() }
    /** It closed. A look still waiting is dropped, so a later purchase does not switch what nobody asked for. */
    fun supportClosed() = change { model.supportSheetClosed() }
    /** A purchase went through: every look is open, and the one that waited is worn. Its name, if there was one. */
    fun purchased(): String? {
        var kept: String? = null
        change { kept = model.purchaseCompleted()?.lookId }
        return kept
    }

    /** What Swiftly Player on this device says now, [note] null: nothing new. Then a season that is over gives the look before it back. */
    fun follow(note: String?) {
        change {
            support(note)
            // Tried on, and in the meantime it was unlocked: it stays.
            if (model.isPreviewing() && model.mayWear(model.shown())) model.keep()
        }
        change { model.endSeason(seconds(), offset()) }
    }

    /** This app's own support ended. What the player passed on may still count. */
    fun supportEnded() = change { model.setSupporter(false); support(null) }

    /** A season is over: back to the look worn before it, quietly, when a window opens. */
    fun endSeasonIfOver() {
        if (!model.endSeason(seconds(), offset())) return
        face = read()
        Theme.applyTones(palette.accent.tones)
    }

    private fun support(note: String?) { if (own()) model.setSupporter(true) else model.followPlayer(note, seconds()) }

    /** What may be worn is kept; anything else is only tried on. */
    private fun put(next: LookSelectionInfo) {
        if (model.mayWear(next)) { endTry(); model.choose(next); return }
        if (!model.isPreviewing()) model.beginPreview()
        // A look that is tried on shows its own colour, as in the player.
        model.tryOn(if (next.glow == null || next.glow == "off") next.copy(glow = "soft") else next)
    }

    private fun endTry() { if (model.isPreviewing()) model.endPreview() }

    /** A choice the device could not keep changes nothing. */
    private fun change(act: () -> Unit) { attempt(act); face = read() }
    private fun attempt(act: () -> Unit) { runCatching(act).onFailure { Log.w("SwiftlyMusic", "looks: $it") } }

    private fun read(): Face {
        val now = seconds()
        val offset = offset()
        val shown = model.selection()
        val palette = paletteOf(shown)
        val saved = model.saved()
        val all = model.pickerLooks(now, offset).map(info)
        val owned = model.owned()
        val on = model.effectsOn()
        val trying = model.isPreviewing()
        // Without a season there is nothing to ask the calendar.
        val snowy = palette.look.run { seasonId != null && season.snow(id) && season.active(id, now, offset) }
        // A support that ended keeps the choice on the device, but shows neither its look nor its icon.
        val kept = if (trying) paletteOf(if (model.mayWear(saved)) saved else plain(ORIGINAL)) else palette
        return Face(shown, palette, info(saved.lookId), kept.iconName, all, all.filterNot { it.isGift && it.id !in owned || model.mayWear(plain(it.id)) }.map { it.id }.toSet(), model.isSupporter(),
                    on, trying, snowy, snowy && season.snows(palette.look.id, on, now, offset))
    }

    private fun plain(id: String) = LookSelectionInfo(id, null, null, null)
    private fun seconds(): Double = clock() / 1000.0
    private fun offset(): Long = clock().let { TimeZone.getDefault().getOffset(it) / 1000L }

    private companion object {
        const val ORIGINAL = "original"
        val Accents = listOf("violet", "teal", "coral", "gold", "emerald")
    }
}

/** The name in the app's language. */
val LookInfo.word: String get() = translated(nameKey)

internal fun UInt.colour() = Color(0xFF000000L or toLong())

/** An accent without a warning of its own keeps the app's. */
internal val LookAccentInfo.tones: Theme.Tones
    get() = warning?.let { Theme.Tones(main.colour(), light.colour(), quiet.colour(), on.colour(), it.colour()) }
        ?: Theme.Tones(main.colour(), light.colour(), quiet.colour(), on.colour())

/** How strong a page's light in the look's own colour is (the core's `LookGlow.soft`; `Glow.content` is the cover's). */
private const val LookGlowStrength = 0.2f

/** The light in the look's own colour; null while the pages take theirs from the covers, or have none. */
internal val LookPaletteInfo.light: SwiftlyBackdropGlow? get() = if (glow == "soft" || glow == "bright") tone(LookGlowStrength) else null
/** The pages of this look have no light of their own. */
internal val LookPaletteInfo.dark: Boolean get() = glow == "none"
private fun LookPaletteInfo.tone(strength: Float) = SwiftlyBackdropGlow(glowColor.colour(), glowTint?.colour(), strength)

/** The tone of a form's glow and its faint second one; without a look the accent alone. */
internal val LocalLookGlow = compositionLocalOf<LookPaletteInfo?> { null }

@Composable
internal fun formGlow(strength: Float): SwiftlyBackdropGlow =
    LocalLookGlow.current?.tone(strength) ?: SwiftlyBackdropGlow(Theme.accent, null, strength)

/** The accent's tones go over to a new look's with the app's change (iOS `Motion.recolor`). Around everything a window shows. */
@Composable
fun LookTones(looks: Looks, content: @Composable () -> Unit) {
    MovingTones(looks)
    CompositionLocalProvider(LocalLookGlow provides looks.palette, LocalSnows provides looks.snows, content = content)
}

/** By itself, so that the frames of the change compose nothing else here. */
@Composable
private fun MovingTones(looks: Looks) {
    val wanted = looks.palette.accent.tones
    val spec = if (motionReduced()) Motion.fadeReduced<Color>() else Motion.change<Color>()
    val main by animateColorAsState(wanted.main, spec, label = "accent")
    val light by animateColorAsState(wanted.light, spec, label = "accentLight")
    val quiet by animateColorAsState(wanted.quiet, spec, label = "accentQuiet")
    val on by animateColorAsState(wanted.on, spec, label = "onAccent")
    val warning by animateColorAsState(wanted.warning, spec, label = "warning")
    val tones = remember(main, light, quiet, on, warning) { Theme.Tones(main, light, quiet, on, warning) }
    SideEffect { Theme.applyTones(tones) }
}
