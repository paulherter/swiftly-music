package de.paulherter.swiftly.music

import android.content.ClipData
import androidx.activity.compose.BackHandler
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.IntrinsicSize
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.requiredSize
import androidx.compose.foundation.layout.requiredWidth
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.wrapContentSize
import androidx.compose.foundation.text.BasicText
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.colorResource
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.testTag
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import de.paulherter.swiftly.design.SwiftlyTokens
import de.paulherter.swiftly.design.parts.LocalSwiftlyImageLoader
import de.paulherter.swiftly.design.parts.SwiftlyButton
import de.paulherter.swiftly.design.parts.SwiftlyButtonMode
import de.paulherter.swiftly.design.parts.SwiftlyButtonStyle
import de.paulherter.swiftly.design.parts.SwiftlyCode
import de.paulherter.swiftly.design.parts.SwiftlyField
import de.paulherter.swiftly.design.parts.SwiftlyFieldKind
import de.paulherter.swiftly.design.parts.SwiftlyKindChoice
import de.paulherter.swiftly.design.parts.SwiftlyKindGrid
import de.paulherter.swiftly.design.parts.SwiftlyLoginAvatar
import de.paulherter.swiftly.design.parts.SwiftlyLoginText
import de.paulherter.swiftly.design.parts.SwiftlyLoginTextRole
import de.paulherter.swiftly.design.parts.SwiftlyLoginTitle
import de.paulherter.swiftly.design.parts.SwiftlySpinner
import de.paulherter.swiftly.design.parts.SwiftlySwitcher
import de.paulherter.swiftly.design.parts.SwiftlySwitcherMode
import de.paulherter.swiftly.design.parts.SwiftlySwitcherOther
import de.paulherter.swiftly.design.parts.SwiftlySwitcherPerson
import de.paulherter.swiftly.design.parts.swiftlyShake
import de.paulherter.swiftly.design.parts.swiftlyWashPress
import de.paulherter.swiftly.design.smoothRoundedShape
import de.paulherter.swiftly.design.swiftlyText
import de.paulherter.swiftly.music.core.MusicService
import de.paulherter.swiftly.music.core.QuickConnectView
import de.paulherter.swiftly.music.core.ServiceRow
import de.paulherter.swiftly.music.core.SignInIntent
import de.paulherter.swiftly.music.core.SignInStep
import de.paulherter.swiftly.shared.FieldContent
import de.paulherter.swiftly.shared.Glyph
import de.paulherter.swiftly.shared.Theme
import de.paulherter.swiftly.shared.autofillAs
import de.paulherter.swiftly.shared.translated

private enum class SignInPageKind { Waiting, Services, Address, Moved, People, Name, Password, Code }

/**
 * **The sign-in** (iOS `SignInScreen`), drawn from the core's step: which server, its address, who, the password or a code. [leave]
 * goes back to the app when an expired account signs in again; null before there is one. [known]: another person for a server that is
 * asked at once, so the way back leaves instead of asking for an address.
 */
@Composable
fun SignInPage(session: MusicSession, leave: (() -> Unit)?, known: Boolean = false) {
    val view = session.signIn
    val send: (SignInIntent) -> Unit = session::send
    val proof = remember { MusicProof["MusicProofAddress"]?.takeIf { it.isNotEmpty() } }
    // An address known already skips the first page.
    var typing by rememberSaveable { mutableStateOf(proof != null || view.address.isNotEmpty()) }
    var other by rememberSaveable { mutableStateOf(false) }
    var picked by rememberSaveable { mutableStateOf<MusicService?>(null) }
    var address by rememberSaveable { mutableStateOf(proof ?: view.address) }
    var name by rememberSaveable { mutableStateOf("") }
    var password by remember { mutableStateOf("") }
    var jumpPassword by remember { mutableIntStateOf(0) }
    var shake by remember { mutableIntStateOf(0) }
    var wasBusy by remember { mutableStateOf(false) }
    // A wrong answer shakes the field once.
    LaunchedEffect(view.busy) {
        if (wasBusy && !view.busy && view.error != null) shake++
        wasBusy = view.busy
    }
    LaunchedEffect(view.step) { if (view.step == SignInStep.ADDRESS) { other = false; password = "" } }
    LaunchedEffect(view.chosenName) { view.chosenName?.let { name = it }; password = "" }

    val page = when (view.step) {
        SignInStep.ADDRESS, SignInStep.DETECTING -> if (view.services.isNotEmpty() && !typing) SignInPageKind.Services else SignInPageKind.Address
        SignInStep.MOVED -> SignInPageKind.Moved
        SignInStep.CREDENTIALS, SignInStep.SIGNING_IN ->
            if (view.people.isEmpty() || other) SignInPageKind.Name else if (view.chosenName != null) SignInPageKind.Password else SignInPageKind.People
        SignInStep.QUICK_CONNECT -> if (view.quickConnect != null) SignInPageKind.Code else SignInPageKind.Waiting
        SignInStep.SIGNED_IN -> SignInPageKind.Waiting
    }
    val toAddress = { if (known && leave != null) leave() else send(SignInIntent.ChangeAddress) }
    val back: (() -> Unit)? = when (page) {
        SignInPageKind.Waiting -> null
        SignInPageKind.Services -> leave
        SignInPageKind.Address -> if (view.services.isEmpty()) leave else ({ if (view.busy) send(SignInIntent.Reset); typing = false })
        SignInPageKind.Moved, SignInPageKind.People -> toAddress
        SignInPageKind.Name -> if (view.people.isNotEmpty()) ({ other = false }) else toAddress
        // The same person again lets go of them.
        SignInPageKind.Password -> ({ view.people.firstOrNull { it.chosen }?.let { send(SignInIntent.ChoosePerson(it.id)) }; Unit })
        SignInPageKind.Code -> ({ send(SignInIntent.CancelQuickConnect) })
    }
    BackHandler(back != null) { back?.invoke() }

    val connect = { if (address.isNotBlank() && !view.busy) send(SignInIntent.SubmitAddress(address.trim(), emptyList())) }
    val signIn = { if (name.isNotBlank() && !view.busy) send(SignInIntent.SubmitCredentials(name.trim(), password)) }
    val quickLink: @Composable () -> Unit = {
        view.quickConnectLabel?.let { Link(it, Modifier.padding(top = SwiftlyTokens.Spacing.sm.dp), accent = true, enabled = !view.busy) { send(SignInIntent.StartQuickConnect) } }
    }
    val changeAddress: @Composable () -> Unit = { view.changeAddressLabel?.takeIf { !known }?.let { Link(it, enabled = !view.busy, action = toAddress) } }
    val passwordField: @Composable (Modifier) -> Unit = { modifier ->
        Field(password, { password = it }, Glyph.Padlock, view.passwordLabel, modifier.swiftlyShake(shake), SwiftlyFieldKind.Password, focus = jumpPassword, submit = signIn)
    }

    when (page) {
        SignInPageKind.Waiting -> FormPage(null) {
            Slot { Mark(view.service ?: picked) }
            SwiftlySpinner(Modifier.padding(top = SwiftlyTokens.Spacing.cardGap.dp))
        }
        SignInPageKind.Services -> FormPage(back, dock = { Link(translated("Adresse eingeben")) { picked = null; typing = true } }) {
            Slot { AppMark() }
            Title(translated("Welchen Server hast du?"))
            Services(view.services) { picked = it; typing = true }
        }
        SignInPageKind.Address -> FormPage(back, dock = { Primary(translated("Weiter"), view.busy, address.isNotBlank(), connect) }) {
            Slot { Mark(picked) }
            Title(translated("Wo steht dein Server?"))
            Field(address, { address = it }, Glyph.Globe, translated(if (picked == MusicService.JELLYFIN) "jellyfin.beispiel.de" else "musik.beispiel.de"),
                  Modifier.padding(top = SwiftlyTokens.Spacing.cardGap.dp).swiftlyShake(shake), address = true, submit = connect)
            Error(view.error)
        }
        SignInPageKind.Moved -> FormPage(back, dock = { Primary(view.primaryLabel, view.busy) { send(SignInIntent.AnswerMove(true)) }; changeAddress() }) {
            Slot { picked?.let { Mark(it) } }
            Title(view.title, view.subtitle)
        }
        SignInPageKind.People -> FormPage(back, dock = {
            view.quickConnectLabel?.let { Link(it, enabled = !view.busy) { send(SignInIntent.StartQuickConnect) } }
        }) {
            Slot { Mark(view.service) }
            Title(view.peopleTitle ?: view.title)
            SwiftlySwitcher(
                SwiftlySwitcherMode.Screen, view.people.map { SwiftlySwitcherPerson(it.id, it.name, image = it.imageUrl) },
                Modifier.padding(top = SwiftlyTokens.Spacing.cardGap.dp),
                other = SwiftlySwitcherOther(translated("Andere Person"), slot(Glyph.Plus)) { name = ""; other = true },
                accent = Theme.accent, pick = { send(SignInIntent.ChoosePerson(it)) },
            )
            Error(view.error)
        }
        SignInPageKind.Name -> FormPage(back, dock = { Primary(translated("Anmelden"), view.busy, name.isNotBlank(), signIn); changeAddress() }) {
            Slot { Mark(view.service) }
            Title(view.serverName ?: view.title, view.subtitle)
            Field(name, { name = it }, MusicGlyph.CircleUser, view.nameLabel, Modifier.padding(top = SwiftlyTokens.Spacing.cardGap.dp), SwiftlyFieldKind.Username) { jumpPassword++ }
            passwordField(Modifier.padding(top = SwiftlyTokens.Spacing.md.dp))
            Error(view.error)
            quickLink()
        }
        SignInPageKind.Password -> FormPage(back, dock = { Primary(translated("Anmelden"), view.busy, action = signIn) }) {
            val image = view.people.firstOrNull { it.chosen }?.imageUrl
            val picture = LocalSwiftlyImageLoader.current
            Slot { SwiftlyLoginAvatar(name, image = image?.let { url -> { modifier -> picture(url, modifier) } }, size = SlotHeight.value) }
            Title(view.chosenName.orEmpty())
            passwordField(Modifier.padding(top = SwiftlyTokens.Spacing.xl.dp))
            Error(view.error)
            quickLink()
        }
        SignInPageKind.Code -> view.quickConnect?.let { CodePage(it, back) { send(SignInIntent.StartQuickConnect) } }
    }
}

/** The code another device confirms. */
@Composable
private fun CodePage(quick: QuickConnectView, back: (() -> Unit)?, again: () -> Unit) {
    val context = LocalContext.current
    var copied by remember(quick.code) { mutableStateOf(false) }
    FormPage(back, dock = {
        val fresh = quick.newCodeLabel
        val code = quick.code
        if (fresh != null) Primary(fresh, action = again)
        else if (code != null) SwiftlyButton(translated(if (copied) "Kopiert" else "Code kopieren"), SwiftlyButtonStyle(SwiftlyButtonMode.Secondary), {
            context.getSystemService(android.content.ClipboardManager::class.java).setPrimaryClip(ClipData.newPlainText("Quick Connect", code))
            copied = true
        }, Modifier.fillMaxWidth(), glyph = if (Theme.windowWide.value) null else slot(Glyph.Rectangles, 18f))
        Link(quick.passwordLabel) { back?.invoke() }
    }) {
        Slot { Mark(MusicService.JELLYFIN) }
        Title(translated(if (quick.error != null) "Hat nicht geklappt" else if (quick.expired) "Code abgelaufen" else "Dein Code"), quick.hint)
        SwiftlyCode(quick.code.orEmpty().toList(), Modifier.padding(top = SwiftlyTokens.Spacing.cardGap.dp), slots = 6, split = 3, dimmed = quick.expired)
        SwiftlyLoginText(quick.waitLine, SwiftlyLoginTextRole.Hint)
        Error(quick.error)
    }
}

// MARK: Parts

private val SlotHeight = 112.dp

/** One picture slot on top of every page, so the title stands at the same height everywhere. */
@Composable
private fun Slot(content: @Composable () -> Unit) = Box(Modifier.fillMaxWidth().height(SlotHeight), contentAlignment = Alignment.Center) { content() }

@Composable
private fun Title(title: String, line: String? = null) =
    SwiftlyLoginTitle(title, Modifier.padding(top = SwiftlyTokens.Spacing.blockGap.dp), line = line?.takeIf { it.isNotEmpty() })

@Composable
private fun Error(text: String?) = SwiftlyLoginText(text?.takeIf { it.isNotEmpty() }, SwiftlyLoginTextRole.Error)

@Composable
private fun Primary(title: String, busy: Boolean = false, enabled: Boolean = true, action: () -> Unit) =
    SwiftlyButton(title, SwiftlyButtonStyle(SwiftlyButtonMode.Primary, loading = busy, look = ButtonLook), action, Modifier.fillMaxWidth(), enabled = enabled)

@Composable
private fun Link(title: String, modifier: Modifier = Modifier, accent: Boolean = false, enabled: Boolean = true, action: () -> Unit) =
    Box(modifier.fillMaxWidth(), contentAlignment = Alignment.Center) {
        SwiftlyButton(title, SwiftlyButtonStyle(SwiftlyButtonMode.Quiet, stretches = false, tinted = accent, look = ButtonLook), action, enabled = enabled)
    }

/** Not locked while the server is asked: a disabled field drops the keyboard. */
@Composable
private fun Field(text: String, change: (String) -> Unit, glyph: Glyph, placeholder: String, modifier: Modifier, kind: SwiftlyFieldKind = SwiftlyFieldKind.Plain,
                  address: Boolean = false, focus: Int = 0, submit: () -> Unit) =
    SwiftlyField(
        text, change, placeholder, modifier, icon = slot(glyph, FieldGlyph), secret = kind == SwiftlyFieldKind.Password,
        eye = slot(Glyph.EyeOpen, FieldGlyph), eyeOff = slot(Glyph.EyeSlash, FieldGlyph),
        showLabel = translated("Passwort zeigen"), hideLabel = translated("Passwort verbergen"),
        kind = kind, address = address, focusRequest = focus, cursor = Theme.accent,
        entryModifier = Modifier.autofillAs(when (kind) {
            SwiftlyFieldKind.Username -> FieldContent.Username
            SwiftlyFieldKind.Password -> FieldContent.Password
            SwiftlyFieldKind.Plain -> FieldContent.Plain
        }, change), onSubmit = submit,
    )

private const val FieldGlyph = 17f

/** The app's own icon. */
@Composable
internal fun AppMark(side: Dp = 72.dp) =
    Box(Modifier.size(side).clip(smoothRoundedShape(SwiftlyTokens.Radius.tile.dp)).background(colorResource(R.color.ic_launcher_ground)), contentAlignment = Alignment.Center) {
        // The drawing carries the launcher's margin of a quarter around it.
        Image(painterResource(R.drawable.ic_launcher_foreground), null, Modifier.requiredSize(side * 1.5f))
    }

internal val MusicService.brand: Int
    get() = when (this) {
        MusicService.ENGINE -> R.drawable.brand_engine
        MusicService.JELLYFIN -> R.drawable.brand_jellyfin
        MusicService.NAVIDROME -> R.drawable.brand_navidrome
    }

/** The heights that give the marks the same weight (iOS `ServiceMark.swift`). */
internal val MusicService.markHeight: Dp
    get() = when (this) {
        MusicService.ENGINE -> 42.dp
        MusicService.JELLYFIN -> 36.4.dp
        MusicService.NAVIDROME -> 36.dp
    }

internal val MusicService.brandName: String
    get() = when (this) {
        MusicService.ENGINE -> "Swiftly Engine"
        MusicService.JELLYFIN -> "Jellyfin"
        MusicService.NAVIDROME -> "Navidrome"
    }

internal val MusicService.wordmark: Boolean get() = this != MusicService.NAVIDROME

@Composable
private fun BrandImage(service: MusicService) =
    Image(painterResource(service.brand), null, Modifier.height(service.markHeight), contentScale = ContentScale.Fit)

/** Whose server it is; the app's icon before that is known. */
@Composable
private fun Mark(service: MusicService?) {
    if (service == null) return AppMark()
    Column(Modifier.semantics(mergeDescendants = true) { contentDescription = service.brandName },
           Arrangement.spacedBy(SwiftlyTokens.Spacing.sm.dp), Alignment.CenterHorizontally) {
        BrandImage(service)
        if (!service.wordmark) BasicText(service.brandName, style = swiftlyText(SwiftlyTokens.TypeScale.headingCategory).copy(color = Theme.font))
    }
}

@Composable
private fun Services(services: List<ServiceRow>, pick: (MusicService) -> Unit) {
    val choices = services.map { row -> SwiftlyKindChoice(
        id = row.service.name, mark = { BrandImage(row.service) }, name = if (row.service.wordmark) null else row.name, label = row.name,
        identifier = "service-${row.service.name.lowercase()}", onClick = { pick(row.service) },
    ) }
    val room = LocalFormRoom.current
    if (room == null) SwiftlyKindGrid(choices) else WideServices(choices, room)
}

/** On the tablet all of them stand side by side, reaching over the form on both sides as far as there is room (iOS `ServiceTilesWide`). */
@Composable
private fun WideServices(choices: List<SwiftlyKindChoice>, room: Dp) =
    Row(Modifier.padding(top = SwiftlyTokens.Spacing.groupTop.dp).requiredWidth(tilesWidth(room.value).dp).height(IntrinsicSize.Max), Arrangement.spacedBy(SwiftlyTokens.Spacing.tileGap.dp)) {
        for (choice in choices) Column(
            Modifier.weight(1f).fillMaxHeight().clip(smoothRoundedShape(SwiftlyTokens.Radius.group.dp)).background(SwiftlyTokens.Colors.surfaceControl.color)
                .semantics { contentDescription = choice.label; testTag = choice.identifier }.swiftlyWashPress(onClick = choice.onClick)
                .heightIn(min = SwiftlyTokens.Size.welcomeTileSmall.dp).padding(SwiftlyTokens.Spacing.md.dp, SwiftlyTokens.Spacing.lg.dp),
            Arrangement.spacedBy(SwiftlyTokens.Spacing.md.dp, Alignment.CenterVertically), Alignment.CenterHorizontally,
        ) {
            Box(Modifier.height(TileMark), contentAlignment = Alignment.Center) { Box(Modifier.wrapContentSize(unbounded = true)) { choice.mark() } }
            choice.name?.let { BasicText(it, style = swiftlyText(SwiftlyTokens.TypeScale.labelRowTitle).copy(color = Theme.font), maxLines = 1) }
        }
    }

private val TileMark = 36.dp

/** The tiles' row in a form with this much [room]: the form and up to [TilesOver] on either side. */
internal fun tilesWidth(room: Float): Float {
    val free = room - 2 * Theme.edgeSpacing.value
    val form = minOf(free, Theme.formWidth.value)
    return form + 2 * ((free - form) / 2).coerceIn(0f, TilesOver)
}

private const val TilesOver = 66f
