@file:OptIn(ExperimentalFoundationApi::class, ExperimentalComposeUiApi::class)

package de.paulherter.swiftly.music.tv

import android.os.SystemClock
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.gestures.LocalBringIntoViewSpec
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxScope
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.text.BasicText
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshotFlow
import androidx.compose.ui.Alignment
import androidx.compose.ui.ExperimentalComposeUiApi
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.clip
import androidx.compose.ui.focus.FocusDirection
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.input.key.Key
import androidx.compose.ui.input.key.KeyEventType
import androidx.compose.ui.input.key.key
import androidx.compose.ui.input.key.onPreviewKeyEvent
import androidx.compose.ui.input.key.type
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.InterceptPlatformTextInput
import androidx.compose.ui.platform.LocalFocusManager
import androidx.compose.ui.platform.LocalSoftwareKeyboardController
import androidx.compose.ui.platform.PlatformTextInputInterceptor
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.input.PasswordVisualTransformation
import androidx.compose.ui.text.input.VisualTransformation
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import de.paulherter.swiftly.design.SwiftlyMotion
import de.paulherter.swiftly.design.SwiftlyTokens
import de.paulherter.swiftly.design.SwiftlyType
import de.paulherter.swiftly.design.TypeWeight
import de.paulherter.swiftly.design.motion
import de.paulherter.swiftly.design.parts.LocalSwiftlyImageLoader
import de.paulherter.swiftly.design.parts.SwiftlyBackdropMode
import de.paulherter.swiftly.design.parts.SwiftlyCode
import de.paulherter.swiftly.design.parts.SwiftlyDevice
import de.paulherter.swiftly.design.parts.SwiftlyPageBackdrop
import de.paulherter.swiftly.design.parts.SwiftlySpinner
import de.paulherter.swiftly.design.parts.SwiftlyTvLook
import de.paulherter.swiftly.design.smoothRoundedShape
import de.paulherter.swiftly.music.Symbol
import de.paulherter.swiftly.music.asHeading
import de.paulherter.swiftly.music.brand
import de.paulherter.swiftly.music.brandName
import de.paulherter.swiftly.music.core.MusicService
import de.paulherter.swiftly.music.core.QuickConnectView
import de.paulherter.swiftly.music.formGlow
import de.paulherter.swiftly.music.markHeight
import de.paulherter.swiftly.music.wordmark
import de.paulherter.swiftly.shared.FieldContent
import de.paulherter.swiftly.shared.Glyph
import de.paulherter.swiftly.shared.Theme
import de.paulherter.swiftly.shared.autofillAs
import de.paulherter.swiftly.shared.translated
import kotlinx.coroutines.flow.first

// The parts of the sign-in on the TV (`MusicTVSignInParts.swift`); the pages of the settings with a field or a button take them too.

/** The measures of the sign-in, the numbers of `MusicTVSignInSpec`. */
internal object TvFormSpec {
    /** Where the slot above the title begins. */
    val top = 190.dp
    val topPeople = 110.dp
    val topExpired = 150.dp
    val topCode = 200.dp
    val slot = 150.dp
    val gap = 20.dp
    val servicesGap = 22.dp
    val servicesLift = 9.dp
    val servicesTiles = 58.dp
    val servicesButton = 59.dp
    val icon = 112.dp
    val column = 760.dp
    val message = 900.dp
    val tileWidth = 400.dp
    val tileHeight = 200.dp
    const val markInTile = 2.2f
    const val markOnPage = 1.45f
    const val markWord = 17f
    val field = SwiftlyTokens.TV.Metrics.fieldH.dp
    val fieldInset = 32.dp
    val fieldGlyph = 34.dp
    const val glyphFocused = 0.55f
    const val placeholderFocused = 0.45f
    /** A service's tile is a picture: it grows. */
    const val tileScale = 1.06f
    val linkHeight = SwiftlyTokens.TV.Size.primaryHeight.dp
    /** The room over and under the people, so the grown one is not cut off. */
    val peopleAir = SwiftlyTokens.TV.Spacing.sm.dp
    val facePlus = 48.dp
    val faceLine = 2.dp
    val faceToName = 8.dp
    const val faceLetter = 0.42f
    const val expiredCode = 0.35f
    const val glowBright = 0.32f
    const val glowSoft = 0.2f
    const val HANDOFF_MS = 500L
}

internal fun tvText(size: Float, weight: TypeWeight = TypeWeight.Regular) = SwiftlyType.plain(size, weight).copy(color = White)

@Composable
internal fun BoxScope.TvFormGlow(bright: Boolean = false) =
    SwiftlyPageBackdrop(SwiftlyBackdropMode.Home, Modifier.align(Alignment.TopCenter), SwiftlyDevice.Tv,
                        glow = formGlow(if (bright) TvFormSpec.glowBright else TvFormSpec.glowSoft))

/** The frame of a page: a slot for the mark or the face, the title, and one column under it. It scrolls when open headers or the keyboard need it. */
@Composable
internal fun TvForm(title: String, line: String? = null, top: Dp = TvFormSpec.top, gap: Dp = TvFormSpec.gap, mark: (@Composable () -> Unit)? = null, content: @Composable ColumnScope.() -> Unit) =
    CompositionLocalProvider(LocalBringIntoViewSpec provides rememberKept(TvSpec.edge, TvSpec.edge)) {
        Column(Modifier.fillMaxSize().imePadding().verticalScroll(rememberScrollState()).padding(top = top, bottom = TvSpec.barTop), horizontalAlignment = Alignment.CenterHorizontally) {
            if (mark != null) Box(Modifier.padding(bottom = gap).height(TvFormSpec.slot), contentAlignment = Alignment.BottomCenter) { mark() }
            TvFormTitle(title, line)
            Column(Modifier.widthIn(min = TvFormSpec.column), horizontalAlignment = Alignment.CenterHorizontally, content = content)
        }
    }

/** The title and its second line; without words the line takes no room. */
@Composable
internal fun TvFormTitle(title: String, line: String? = null) = Column(Modifier.widthIn(max = TvFormSpec.message), horizontalAlignment = Alignment.CenterHorizontally) {
    BasicText(title, Modifier.asHeading(), TvType.pageTitle.copy(textAlign = TextAlign.Center))
    if (!line.isNullOrEmpty()) BasicText(line, Modifier.padding(top = SwiftlyTokens.TV.Spacing.sm.dp), TvType.meta.copy(color = Theme.fontQuiet, textAlign = TextAlign.Center))
}

/** A button as wide as the fields, or as wide as its word ([width] null). [busy]: its ring stands beside the word, so the focus stays on it.
 * [dim]: there is nothing to send yet; it can still be reached, and the press leads to what is missing. */
@Composable
internal fun TvFormButton(places: TvPlaces, key: Any, title: String, modifier: Modifier = Modifier, busy: Boolean = false, dim: Boolean = false, width: Dp? = TvFormSpec.column, action: () -> Unit) =
    TvPress(places, key, { if (!busy) action() }, modifier, label = if (busy) "$title, ${translated("Lädt")}" else title) { focused ->
        Row(Modifier.then(if (width != null) Modifier.width(width) else Modifier).height(TvSpec.lowHeight).tvSurface(focused, false, smoothRoundedShape(SwiftlyTvLook.button.dp))
                .padding(horizontal = SwiftlyTokens.TV.Spacing.lg.dp).alpha(if (dim) SwiftlyTokens.State.disabledOpacity else 1f),
            Arrangement.spacedBy(SwiftlyTokens.TV.Spacing.sm.dp, Alignment.CenterHorizontally), Alignment.CenterVertically) {
            if (busy) SwiftlySpinner(color = tvInk(focused), diameter = TvSpec.menuGlyph.value)
            BasicText(title, style = tvText(BUTTON_SIZE, TypeWeight.Semibold).copy(color = tvInk(focused)), maxLines = 1, overflow = TextOverflow.Ellipsis)
        }
    }

private const val BUTTON_SIZE = 30f
/** The small lines of a form: an error, the time a code still counts. */
internal const val FORM_SMALL = 24f

/** The error under a field; without one it takes no room. */
@Composable
internal fun TvFormError(text: String?) {
    if (!text.isNullOrEmpty()) BasicText(text, Modifier.padding(top = SwiftlyTokens.TV.Spacing.sm.dp).widthIn(max = TvFormSpec.message).semantics { liveRegion = LiveRegionMode.Polite },
                                         tvText(FORM_SMALL).copy(color = Theme.error, textAlign = TextAlign.Center))
}

/** The keyboard's "Next" is just moving on: the field that takes the focus right after keeps the keyboard open. */
private object TvFormHandoff {
    private var until = 0L
    fun arm() { until = SystemClock.uptimeMillis() + TvFormSpec.HANDOFF_MS }
    fun take(): Boolean = (SystemClock.uptimeMillis() <= until).also { until = 0L }
}

/**
 * **A field for the remote** (the Player's `TvField`): the focus stands on it without a keyboard, OK opens it, and the arrows leave the field
 * again. [secret] shows dots. The keyboard's last key runs [submit]; with [next] it goes on to that place and stays open.
 */
@Composable
internal fun TvFormField(places: TvPlaces, key: Any, value: String, change: (String) -> Unit, label: String, modifier: Modifier = Modifier, placeholder: String = label, glyph: Glyph? = null, secret: Boolean = false,
                         type: KeyboardType = if (secret) KeyboardType.Password else KeyboardType.Text, content: FieldContent = FieldContent.Plain, busy: Boolean = false, next: Any? = null, submit: () -> Unit = { }) {
    var focused by remember { mutableStateOf(false) }
    var typing by remember { mutableStateOf(false) }
    val focus = LocalFocusManager.current
    val keyboard = LocalSoftwareKeyboardController.current
    val done = {
        if (next != null) { TvFormHandoff.arm(); places.ask(next); Unit } else { typing = false; keyboard?.hide(); submit() }
    }
    // Compose opens the keyboard as soon as a field has the focus, and an open keyboard takes every arrow: it waits for OK.
    val waits = remember {
        PlatformTextInputInterceptor { request, session ->
            snapshotFlow { typing }.first { it }
            session.startInputMethod(request)
        }
    }
    val ink = tvInk(focused)
    val style = tvText(FIELD_SIZE).copy(color = ink)
    InterceptPlatformTextInput(waits) {
        BasicTextField(
            value, change, modifier.height(TvFormSpec.field).semantics { contentDescription = label }.autofillAs(content, change)
                .onFocusChanged { focused = it.isFocused; typing = it.isFocused && TvFormHandoff.take() }
                .onPreviewKeyEvent { event ->
                    val way = when (event.key) {
                        Key.DirectionUp -> FocusDirection.Up
                        Key.DirectionDown -> FocusDirection.Down
                        Key.DirectionLeft -> FocusDirection.Left
                        Key.DirectionRight -> FocusDirection.Right
                        else -> null
                    }
                    if (way != null) { if (event.type == KeyEventType.KeyDown) focus.moveFocus(way); true }
                    else if (event.key == Key.DirectionCenter) { if (event.type == KeyEventType.KeyUp && !busy) { typing = true; keyboard?.show() }; true }
                    else false
                }.place(places, key),
            readOnly = busy, textStyle = style, singleLine = true, cursorBrush = SolidColor(ink),
            visualTransformation = if (secret) PasswordVisualTransformation() else VisualTransformation.None,
            keyboardOptions = KeyboardOptions(autoCorrectEnabled = false, keyboardType = type, imeAction = if (next != null) ImeAction.Next else ImeAction.Done),
            keyboardActions = KeyboardActions(onDone = { done() }, onNext = { done() }, onGo = { done() }),
            decorationBox = { inner ->
                Row(Modifier.fillMaxSize().background(if (focused) FocusWhite else Theme.raised, smoothRoundedShape(SwiftlyTokens.TV.Radius.control.dp)).padding(horizontal = TvFormSpec.fieldInset),
                    Arrangement.spacedBy(SwiftlyTokens.TV.Spacing.sm.dp), Alignment.CenterVertically) {
                    if (glyph != null) Symbol(glyph, TvFormSpec.fieldGlyph, color = if (focused) ink.copy(alpha = TvFormSpec.glyphFocused) else Theme.fontVeryQuiet)
                    Box(Modifier.weight(1f), contentAlignment = Alignment.CenterStart) {
                        if (value.isEmpty()) BasicText(placeholder, style = style.copy(color = if (focused) ink.copy(alpha = TvFormSpec.placeholderFocused) else Theme.fontVeryQuiet), maxLines = 1, overflow = TextOverflow.Ellipsis)
                        inner()
                    }
                }
            },
        )
    }
}

private const val FIELD_SIZE = 30f

// Marks and faces

/** A service's mark as the brand ships it; Navidrome's file is a mark alone, so its name stands beside it. */
@Composable
internal fun TvServiceMark(service: MusicService, scale: Float) =
    Row(Modifier.semantics(mergeDescendants = true) { contentDescription = service.brandName }, Arrangement.spacedBy(SwiftlyTokens.TV.Spacing.sm.dp), Alignment.CenterVertically) {
        // The width follows the height: by itself an image never gets wider than its file, and the Engine's is only 112.
        val art = painterResource(service.brand)
        Image(art, null, Modifier.height(service.markHeight * scale).aspectRatio(art.intrinsicSize.width / art.intrinsicSize.height, matchHeightConstraintsFirst = true), contentScale = ContentScale.Fit)
        if (!service.wordmark) BasicText(service.brandName, style = tvText(TvFormSpec.markWord * scale, TypeWeight.Semibold), maxLines = 1)
    }

/** A round picture, or the first letter while there is none. */
@Composable
internal fun TvFormFace(name: String, image: String?, size: Dp) {
    val picture = LocalSwiftlyImageLoader.current
    Box(Modifier.size(size).clip(CircleShape).background(Theme.raised), contentAlignment = Alignment.Center) {
        BasicText(name.trim().take(1).uppercase(), style = tvText(size.value * TvFormSpec.faceLetter, TypeWeight.Semibold).copy(color = Theme.fontQuiet))
        if (image != null) picture(image, Modifier.fillMaxSize())
    }
}

internal class TvPerson(val id: String, val name: String, val image: String?, val under: String? = null)

/** The places of the people, and of "Andere Person". */
internal data class TvPersonPlace(val id: String)
internal data object TvOtherPerson

/** **People side by side** ("Wer hört?", the sign-in): the one with the focus grows, the others step back. The line scrolls once it is wider than the screen. */
@Composable
internal fun TvPeople(places: TvPlaces, people: List<TvPerson>, modifier: Modifier = Modifier, other: (() -> Unit)? = null, pick: (String) -> Unit) = Box(modifier.fillMaxWidth(), contentAlignment = Alignment.TopCenter) {
    // From the button under the row the way leads back to the person it came from.
    val stood = remember { arrayOfNulls<Any>(1) }
    places.at?.let { if (it is TvPersonPlace || it == TvOtherPerson) stood[0] = it }
    CompositionLocalProvider(LocalBringIntoViewSpec provides rememberKept(TvSpec.edge, TvSpec.edge)) {
        Row(Modifier.horizontalScroll(rememberScrollState()).tileRow(places) { stood[0].takeIf { last -> last == TvOtherPerson && other != null || people.any { TvPersonPlace(it.id) == last } } ?: people.firstOrNull()?.let { TvPersonPlace(it.id) } }
                .padding(horizontal = TvSpec.edge, vertical = TvFormSpec.peopleAir), Arrangement.spacedBy(SwiftlyTvLook.personGap.dp)) {
            for (person in people) Face(places, TvPersonPlace(person.id), person.name, person.under, { pick(person.id) }) { TvFormFace(person.name, person.image, SwiftlyTvLook.person.dp) }
            if (other != null) Face(places, TvOtherPerson, translated("Andere Person"), null, other) {
                Box(Modifier.size(SwiftlyTvLook.person.dp).border(TvFormSpec.faceLine, SwiftlyTokens.Colors.borderHairline.color, CircleShape), contentAlignment = Alignment.Center) { Symbol(Glyph.Plus, TvFormSpec.facePlus, color = Theme.fontQuiet) }
            }
        }
    }
}

@Composable
private fun Face(places: TvPlaces, key: Any, name: String, under: String?, action: () -> Unit, picture: @Composable () -> Unit) =
    TvPress(places, key, action, label = listOfNotNull(name, under).joinToString(), scale = SwiftlyTvLook.personFocus) { focused ->
        // Picture and name step back as one layer.
        val share by animateFloatAsState(if (focused) 1f else SwiftlyTvLook.personRest, motion(SwiftlyMotion.Role.Focus), label = "person")
        Column(Modifier.width(SwiftlyTvLook.personField.dp).graphicsLayer { alpha = share }, Arrangement.spacedBy(TvFormSpec.faceToName), Alignment.CenterHorizontally) {
            picture()
            Column(horizontalAlignment = Alignment.CenterHorizontally) {
                BasicText(name, style = tvText(FACE_NAME).copy(textAlign = TextAlign.Center), maxLines = 2, overflow = TextOverflow.Ellipsis)
                if (under != null) BasicText(under, style = TvType.meta.copy(color = Theme.fontVeryQuiet, textAlign = TextAlign.Center), maxLines = 1, overflow = TextOverflow.Ellipsis)
            }
        }
    }

private const val FACE_NAME = 30f

// Quick Connect

private data object TvFormNewCode
private data object TvFormToPassword

/** **The code another device confirms**: how long it still counts; after it ran out it fades and a new one can be fetched. */
@Composable
internal fun TvFormCode(quick: QuickConnectView?, again: () -> Unit, back: () -> Unit) {
    val places = remember { TvPlaces() }
    // The code that ran out stays, dimmed; the core no longer hands it over.
    var last by remember { mutableStateOf<String?>(null) }
    LaunchedEffect(quick?.code) { quick?.code?.let { last = it } }
    val fresh = quick?.newCodeLabel
    // The buttons come with the answer, and "Neuer Code" gets the focus when it appears.
    TvHolds(places, if (fresh != null) TvFormNewCode else TvFormToPassword, again = quick != null)
    LaunchedEffect(fresh != null) { if (fresh != null) places.take(TvFormNewCode) }
    Column(Modifier.fillMaxSize().padding(top = TvFormSpec.topCode), horizontalAlignment = Alignment.CenterHorizontally) {
        if (quick == null) { SwiftlySpinner(Modifier.padding(top = TvFormSpec.slot), diameter = TvFormSpec.facePlus.value); return@Column }
        TvFormTitle(quick.title, quick.error ?: quick.hint)
        val code = quick.code ?: last
        if (code != null) SwiftlyCode(code.toList(), Modifier.padding(top = SwiftlyTokens.TV.Spacing.xl.dp).alpha(if (quick.code != null && !quick.expired) 1f else TvFormSpec.expiredCode), slots = CODE_SLOTS, device = SwiftlyDevice.Tv)
        quick.waitLine?.takeIf { it.isNotEmpty() }?.let { BasicText(it, Modifier.padding(top = SwiftlyTokens.TV.Spacing.lg.dp), tvText(FORM_SMALL).digits().copy(color = Theme.fontQuiet)) }
        Row(Modifier.padding(top = SwiftlyTokens.TV.Spacing.xl.dp), Arrangement.spacedBy(SwiftlyTokens.TV.Spacing.md.dp)) {
            if (fresh != null) TvFormButton(places, TvFormNewCode, fresh, width = null, action = again)
            TvFormButton(places, TvFormToPassword, quick.passwordLabel, width = null, action = back)
        }
    }
}

private const val CODE_SLOTS = 6
