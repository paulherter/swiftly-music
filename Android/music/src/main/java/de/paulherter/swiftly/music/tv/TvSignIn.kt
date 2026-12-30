package de.paulherter.swiftly.music.tv

import androidx.activity.compose.BackHandler
import androidx.compose.animation.Crossfade
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.text.BasicText
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableStateListOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshots.SnapshotStateList
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.unit.dp
import de.paulherter.swiftly.design.SwiftlyTokens
import de.paulherter.swiftly.design.parts.SwiftlyTvLook
import de.paulherter.swiftly.design.smoothRoundedShape
import de.paulherter.swiftly.music.AppMark
import de.paulherter.swiftly.music.MusicGlyph
import de.paulherter.swiftly.music.MusicProof
import de.paulherter.swiftly.music.MusicSession
import de.paulherter.swiftly.music.Symbol
import de.paulherter.swiftly.music.brandName
import de.paulherter.swiftly.music.core.AccountRow
import de.paulherter.swiftly.music.core.MusicService
import de.paulherter.swiftly.music.core.OwnHeader
import de.paulherter.swiftly.music.core.SignInIntent
import de.paulherter.swiftly.music.core.SignInStep
import de.paulherter.swiftly.music.core.SignInView
import de.paulherter.swiftly.music.core.ownHeaderLocked
import de.paulherter.swiftly.shared.FieldContent
import de.paulherter.swiftly.shared.Glyph
import de.paulherter.swiftly.shared.Motion
import de.paulherter.swiftly.shared.Theme
import de.paulherter.swiftly.shared.translated
import kotlinx.coroutines.launch

/** The pages of the sign-in; which one stands is the core's step, and what was pressed on the first. */
internal enum class TvSignInStop { Services, Address, Moved, People, Name, Password, Code }

/** [typing]: the first page is left. [other]: "Andere Person", the name is typed although the server lists people. */
internal fun tvSignInStop(step: SignInStep, services: Boolean, people: Boolean, chosen: Boolean, typing: Boolean, other: Boolean): TvSignInStop = when (step) {
    SignInStep.ADDRESS, SignInStep.DETECTING -> if (typing || !services) TvSignInStop.Address else TvSignInStop.Services
    SignInStep.MOVED -> TvSignInStop.Moved
    SignInStep.QUICK_CONNECT -> TvSignInStop.Code
    SignInStep.CREDENTIALS, SignInStep.SIGNING_IN, SignInStep.SIGNED_IN -> if (!people || other) TvSignInStop.Name else if (chosen) TvSignInStop.Password else TvSignInStop.People
}

private enum class TvSignInSpot { TypeAddress, Address, More, Primary, Second, Third, Name, Password }

/** The stored sign-in ran out. */
internal fun tvAsksAgain(account: AccountRow): Boolean = account.expired || MusicProof["MusicProofTv"] == "renew"

/** The whole sign-in in the root, or only the password when the stored sign-in ran out (`MusicTVSignIn`). [leave] goes back to the app. */
@Composable
internal fun TvSignIn(session: MusicSession, leave: (() -> Unit)?) {
    var known by remember { mutableStateOf(session.active?.takeIf(::tvAsksAgain)) }
    val front = LocalTvFront.current
    Crossfade(known, Modifier.fillMaxSize().background(Theme.reason), Motion.change(), label = "sign-in") { account ->
        TvFront(front && account == known) {
            if (account != null) TvSignInAgain(session, account, translated("Anderes Konto"), leave) { session.send(SignInIntent.Reset); known = null }
            else TvSignInFlow(session, leave = leave)
        }
    }
}

/**
 * **The pages from the service to the password** (`MusicTVSignInFlow`), one press for everything but an address, a name or a password. Back
 * goes one step back; [leave] closes it from its first page. [preset]: the address it begins with ("Konto hinzufügen").
 */
@Composable
internal fun TvSignInFlow(session: MusicSession, preset: String = "", leave: (() -> Unit)? = null) {
    val view = session.signIn
    val send: (SignInIntent) -> Unit = session::send
    val begun = remember { preset.ifEmpty { MusicProof["MusicProofAddress"].orEmpty() } }
    // The sign-in before this one still says that it is done, until the core has begun again.
    var began by remember { mutableStateOf(false) }
    if (view.step != SignInStep.SIGNED_IN) began = true
    val step = if (began) view.step else SignInStep.ADDRESS
    var address by remember { mutableStateOf(begun) }
    var typing by remember { mutableStateOf(begun.isNotEmpty()) }
    var picked by remember { mutableStateOf<MusicService?>(null) }
    var other by remember { mutableStateOf(false) }
    var name by remember { mutableStateOf("") }
    var password by remember { mutableStateOf("") }
    val headers = remember { mutableStateListOf<TvHeaderRow>() }
    // Another server: what was typed for the last one is gone.
    var before by remember { mutableStateOf(view.step) }
    LaunchedEffect(view.step) {
        if (view.step == SignInStep.CREDENTIALS && before == SignInStep.DETECTING) { name = ""; password = ""; other = false }
        before = view.step
    }
    var chosen by remember { mutableStateOf(view.chosenName) }
    LaunchedEffect(view.chosenName) {
        val now = view.chosenName
        password = ""
        if (now != null) name = now else if (name == chosen) name = ""
        chosen = now
    }

    val stop = tvSignInStop(step, view.services.isNotEmpty(), view.people.isNotEmpty(), view.chosenName != null, typing, other)
    val toAddress = { send(SignInIntent.ChangeAddress); typing = true }
    val back: (() -> Unit)? = when (stop) {
        TvSignInStop.Services -> leave
        TvSignInStop.Address -> if (leave != null && preset.isNotEmpty() || view.services.isEmpty()) leave else ({ if (view.busy) send(SignInIntent.Reset); picked = null; typing = false })
        TvSignInStop.Moved, TvSignInStop.People -> toAddress
        TvSignInStop.Name -> if (view.people.isEmpty() || view.busy) toAddress else ({ other = false; name = view.chosenName.orEmpty(); password = "" })
        // The same person again lets go of them.
        TvSignInStop.Password -> ({ view.people.firstOrNull { it.chosen }?.let { send(SignInIntent.ChoosePerson(it.id)) }; Unit })
        TvSignInStop.Code -> ({ send(SignInIntent.CancelQuickConnect) })
    }
    val front = LocalTvFront.current
    BackHandler(front && back != null) { back?.invoke() }

    Box(Modifier.fillMaxSize().background(Theme.reason)) {
        TvFormGlow(bright = stop == TvSignInStop.Services)
        Crossfade(stop, animationSpec = Motion.change(), label = "page") { shown ->
            TvFront(front && shown == stop) {
                val places = remember { TvPlaces() }
                val scope = rememberCoroutineScope()
                val go = { spot: Any -> scope.launch { places.take(spot) }; Unit }
                // Header values are credentials: they go to the core and nowhere else.
                val connect = { if (!view.busy) { if (address.isBlank()) go(TvSignInSpot.Address) else send(SignInIntent.SubmitAddress(address.trim(), headers.sendable())) } }
                val signIn = { if (!view.busy) { if (name.isBlank()) go(TvSignInSpot.Name) else send(SignInIntent.SubmitCredentials(name.trim(), password)) } }
                val onPage: @Composable () -> Unit = { (view.service ?: picked)?.let { TvServiceMark(it, TvFormSpec.markOnPage) } }
                val second = Modifier.padding(top = SwiftlyTokens.TV.Spacing.sm.dp)
                val passwordField: @Composable (Modifier) -> Unit = { modifier ->
                    TvFormField(places, TvSignInSpot.Password, password, { password = it }, view.passwordLabel, modifier.width(TvFormSpec.column), glyph = Glyph.Padlock, secret = true, content = FieldContent.Password, busy = view.busy, submit = signIn)
                }
                val quick: @Composable () -> Unit = { view.quickConnectLabel?.let { TvFormButton(places, TvSignInSpot.Second, it, second) { if (!view.busy) send(SignInIntent.StartQuickConnect) } } }
                val change: @Composable () -> Unit = { view.changeAddressLabel?.let { TvFormButton(places, TvSignInSpot.Third, it, second) { if (!view.busy) toAddress() } } }
                when (shown) {
                    TvSignInStop.Services -> {
                        TvHolds(places, picked ?: view.services.firstOrNull()?.service ?: TvSignInSpot.TypeAddress)
                        TvForm(translated("Welchen Server hast du?"), gap = TvFormSpec.servicesGap, mark = { Box(Modifier.padding(bottom = TvFormSpec.servicesLift)) { AppMark(TvFormSpec.icon) } }) {
                            Row(Modifier.padding(top = TvFormSpec.servicesTiles), Arrangement.spacedBy(SwiftlyTokens.TV.Spacing.tileGap.dp)) {
                                for (row in view.services) TvPress(places, row.service, { picked = row.service; typing = true }, label = row.service.brandName, scale = TvFormSpec.tileScale) { focused ->
                                    Box(Modifier.size(TvFormSpec.tileWidth, TvFormSpec.tileHeight).background(if (focused) Theme.raised else Theme.area, smoothRoundedShape(SwiftlyTvLook.row.dp)), contentAlignment = Alignment.Center) {
                                        TvServiceMark(row.service, TvFormSpec.markInTile)
                                    }
                                }
                            }
                            TvFormButton(places, TvSignInSpot.TypeAddress, translated("Adresse eingeben"), Modifier.padding(top = TvFormSpec.servicesButton), width = null) { picked = null; typing = true }
                        }
                    }
                    TvSignInStop.Address -> {
                        TvHolds(places, TvSignInSpot.Address)
                        AfterFailure(view, places, TvSignInSpot.Primary)
                        TvForm(translated("Wo steht dein Server?"), mark = { picked?.let { TvServiceMark(it, TvFormSpec.markOnPage) } ?: AppMark(TvFormSpec.icon) }) {
                            TvFormField(places, TvSignInSpot.Address, address, { address = it }, view.addressLabel, Modifier.padding(top = SwiftlyTokens.TV.Spacing.xl.dp).width(TvFormSpec.column),
                                        placeholder = translated(if (picked == MusicService.JELLYFIN) "jellyfin.beispiel.de" else "musik.beispiel.de"), glyph = Glyph.Globe, type = KeyboardType.Uri, busy = view.busy, submit = connect)
                            TvFormError(view.error)
                            Advanced(places, headers)
                            TvFormButton(places, TvSignInSpot.Primary, translated(if (view.error == null) "Weiter" else "Nochmal"), second, busy = view.busy, dim = address.isBlank(), action = connect)
                        }
                    }
                    TvSignInStop.Moved -> {
                        TvHolds(places, TvSignInSpot.Primary)
                        TvForm(view.title, view.subtitle, mark = { picked?.let { TvServiceMark(it, TvFormSpec.markOnPage) } }) {
                            TvFormButton(places, TvSignInSpot.Primary, view.primaryLabel, Modifier.padding(top = SwiftlyTokens.TV.Spacing.xl.dp), busy = view.busy) { send(SignInIntent.AnswerMove(true)) }
                            change()
                        }
                    }
                    TvSignInStop.People -> {
                        // Back from the password the focus is on the person again.
                        val from = view.people.firstOrNull { it.name == chosen } ?: view.people.firstOrNull()
                        TvHolds(places, from?.let { TvPersonPlace(it.id) } ?: TvOtherPerson)
                        TvForm(view.peopleTitle ?: view.title, top = TvFormSpec.topPeople, mark = onPage) {
                            TvPeople(places, view.people.map { TvPerson(it.id, it.name, it.imageUrl) }, Modifier.padding(top = SwiftlyTokens.TV.Spacing.xl.dp - TvFormSpec.peopleAir), other = { name = ""; other = true }) { if (!view.busy) send(SignInIntent.ChoosePerson(it)) }
                            view.quickConnectLabel?.let { TvFormButton(places, TvSignInSpot.Second, it, Modifier.padding(top = SwiftlyTokens.TV.Spacing.xl.dp - TvFormSpec.peopleAir), width = null) { if (!view.busy) send(SignInIntent.StartQuickConnect) } }
                            TvFormError(view.error)
                        }
                    }
                    TvSignInStop.Name -> {
                        TvHolds(places, TvSignInSpot.Name)
                        AfterFailure(view, places, TvSignInSpot.Password)
                        TvForm(view.serverName ?: view.title, mark = onPage) {
                            TvFormField(places, TvSignInSpot.Name, name, { name = it }, view.nameLabel, Modifier.padding(top = SwiftlyTokens.TV.Spacing.xl.dp).width(TvFormSpec.column), glyph = MusicGlyph.CircleUser, content = FieldContent.Username, busy = view.busy, next = TvSignInSpot.Password)
                            passwordField(second)
                            TvFormError(view.error)
                            TvFormButton(places, TvSignInSpot.Primary, translated("Anmelden"), Modifier.padding(top = SwiftlyTokens.TV.Spacing.lg.dp), busy = view.busy, dim = name.isBlank(), action = signIn)
                            quick()
                            change()
                        }
                    }
                    TvSignInStop.Password -> {
                        TvHolds(places, TvSignInSpot.Password)
                        AfterFailure(view, places, TvSignInSpot.Password)
                        TvForm(view.chosenName ?: name, mark = { TvFormFace(name, view.people.firstOrNull { it.chosen }?.imageUrl, TvFormSpec.slot) }) {
                            passwordField(Modifier.padding(top = SwiftlyTokens.TV.Spacing.xl.dp))
                            TvFormError(view.error)
                            TvFormButton(places, TvSignInSpot.Primary, translated("Anmelden"), Modifier.padding(top = SwiftlyTokens.TV.Spacing.lg.dp), busy = view.busy, action = signIn)
                            quick()
                        }
                    }
                    TvSignInStop.Code -> TvFormCode(view.quickConnect, { send(SignInIntent.StartQuickConnect) }) { send(SignInIntent.CancelQuickConnect) }
                }
            }
        }
    }
}

/** After a wrong answer the remote stands on what is needed next: "Nochmal", or the password. */
@Composable
private fun AfterFailure(view: SignInView, places: TvPlaces, spot: Any) {
    var was by remember { mutableStateOf(false) }
    LaunchedEffect(view.busy) {
        val failed = was && !view.busy && view.error != null
        was = view.busy
        if (failed) places.take(spot)
    }
}

// Signing in again

/** What the password does while the server is still asked for its address (`SignInAgainRun`). */
internal enum class TvAgainMove { Send, Ask, Wait, Stop }

/** The press on "Anmelden". */
internal fun tvAgainPressed(step: SignInStep): TvAgainMove = when (step) {
    SignInStep.CREDENTIALS -> TvAgainMove.Send
    SignInStep.DETECTING -> TvAgainMove.Wait
    else -> TvAgainMove.Ask
}

/** The core moved on while the password waits. */
internal fun tvAgainMoved(step: SignInStep, failed: Boolean): TvAgainMove = when (step) {
    SignInStep.CREDENTIALS -> TvAgainMove.Send
    SignInStep.MOVED, SignInStep.QUICK_CONNECT -> TvAgainMove.Stop
    SignInStep.ADDRESS -> if (failed) TvAgainMove.Stop else TvAgainMove.Wait
    else -> TvAgainMove.Wait
}

/**
 * **"Melde dich neu an"**: who and where are known, only the password is missing. The server is asked silently at once; pressed before it
 * answered, the password waits. [other]: the last button, with the word [otherTitle]; [leave]: back.
 */
@Composable
internal fun TvSignInAgain(session: MusicSession, account: AccountRow, otherTitle: String, leave: (() -> Unit)?, other: () -> Unit) {
    val view = session.signIn
    var password by remember { mutableStateOf("") }
    var waits by remember { mutableStateOf(false) }
    val ask = { session.send(SignInIntent.SubmitAddress(account.key.substringBefore("|"), session.core.ownHeaders(account.key))) }
    val submit = { session.send(SignInIntent.SubmitCredentials(account.userName, password)) }
    LaunchedEffect(Unit) { session.send(SignInIntent.Reset); ask() }
    val busy = waits || view.step == SignInStep.SIGNING_IN
    fun signIn() {
        if (busy) return
        val move = tvAgainPressed(view.step)
        if (move == TvAgainMove.Send) return submit()
        waits = true
        if (move == TvAgainMove.Ask) ask()
    }
    LaunchedEffect(view.step, view.error) {
        if (waits) when (tvAgainMoved(view.step, view.error != null)) {
            TvAgainMove.Send -> { waits = false; submit() }
            TvAgainMove.Stop -> waits = false
            else -> Unit
        }
    }
    val code = view.step == SignInStep.QUICK_CONNECT
    val front = LocalTvFront.current
    BackHandler(front && (code || leave != null)) { if (code) session.send(SignInIntent.CancelQuickConnect) else leave?.invoke() }
    Box(Modifier.fillMaxSize().background(Theme.reason)) {
        TvFormGlow()
        Crossfade(code, animationSpec = Motion.change(), label = "again") { shown ->
            TvFront(front && shown == code) {
                if (shown) TvFormCode(view.quickConnect, { session.send(SignInIntent.StartQuickConnect) }) { session.send(SignInIntent.CancelQuickConnect) }
                else {
                    val places = remember { TvPlaces() }
                    val moved = view.step == SignInStep.MOVED
                    TvHolds(places, if (moved) TvSignInSpot.Primary else TvSignInSpot.Password, again = moved)
                    LaunchedEffect(view.error, busy) { if (view.error != null && !busy && places.last != null) places.take(TvSignInSpot.Password) }
                    TvForm(if (moved) view.title else translated("Melde dich neu an"), if (moved) view.subtitle else "${account.userName} · ${account.serverName}", TvFormSpec.topExpired,
                           mark = { TvFormFace(account.userName, account.imageUrl, TvFormSpec.slot) }) {
                        val second = Modifier.padding(top = SwiftlyTokens.TV.Spacing.sm.dp)
                        if (moved) TvFormButton(places, TvSignInSpot.Primary, view.primaryLabel, Modifier.padding(top = SwiftlyTokens.TV.Spacing.xl.dp)) { session.send(SignInIntent.AnswerMove(true)) }
                        else {
                            TvFormField(places, TvSignInSpot.Password, password, { password = it }, view.passwordLabel, Modifier.padding(top = SwiftlyTokens.TV.Spacing.xl.dp).width(TvFormSpec.column),
                                        glyph = Glyph.Padlock, secret = true, content = FieldContent.Password, busy = busy) { signIn() }
                            TvFormError(view.error)
                            TvFormButton(places, TvSignInSpot.Primary, translated("Anmelden"), Modifier.padding(top = SwiftlyTokens.TV.Spacing.lg.dp), busy = busy) { signIn() }
                            view.quickConnectLabel?.takeIf { view.step == SignInStep.CREDENTIALS }?.let { TvFormButton(places, TvSignInSpot.Second, it, second) { if (!busy) session.send(SignInIntent.StartQuickConnect) } }
                        }
                        TvFormButton(places, TvSignInSpot.Third, otherTitle, second, action = other)
                    }
                }
            }
        }
    }
}

// Own headers

/** One header as it is typed; [id] keeps its fields and the focus apart from the others. */
internal data class TvHeaderRow(val id: Int, val name: String = "", val value: String = "")

internal enum class TvHeaderPart { Name, Value, Remove }
internal data class TvHeaderPlace(val id: Int, val part: TvHeaderPart)
internal data object TvHeaderAdd

/** What of the rows goes out: only whole pairs. */
internal fun List<TvHeaderRow>.sendable(): List<OwnHeader> = filter { it.name.isNotBlank() && it.value.isNotBlank() }.map { OwnHeader(it.name.trim(), it.value.trim()) }

/** Where the focus goes before the row at [at] of [ids] goes away: the next one, else the one before, else the button under them. */
internal fun afterRemoval(ids: List<Int>, at: Int): Any = (ids.getOrNull(at + 1) ?: ids.getOrNull(at - 1))?.let { TvHeaderPlace(it, TvHeaderPart.Remove) } ?: TvHeaderAdd

/** The pairs of name and value, each with its round button to remove it, and "Header hinzufügen". The values are credentials: dots. */
@Composable
internal fun TvHeaderFields(places: TvPlaces, rows: SnapshotStateList<TvHeaderRow>) {
    val scope = rememberCoroutineScope()
    Column(verticalArrangement = Arrangement.spacedBy(TvSettingsSpec.pairGap)) {
        for (row in rows) key(row.id) {
            fun set(next: TvHeaderRow) { val at = rows.indexOfFirst { it.id == row.id }; if (at >= 0) rows[at] = next }
            // The button stands beside the fields, so these keep the width of all others.
            Row(Modifier.padding(start = TvSettingsSpec.removeReach), Arrangement.spacedBy(TvSettingsSpec.removeReach - TvSpec.button), Alignment.CenterVertically) {
                Column(Modifier.width(TvFormSpec.column), Arrangement.spacedBy(SwiftlyTokens.TV.Spacing.sm.dp)) {
                    TvFormField(places, TvHeaderPlace(row.id, TvHeaderPart.Name), row.name, { set(row.copy(name = it)) }, translated("Name"), Modifier.fillMaxWidth(), type = KeyboardType.Uri, next = TvHeaderPlace(row.id, TvHeaderPart.Value))
                    TvFormField(places, TvHeaderPlace(row.id, TvHeaderPart.Value), row.value, { set(row.copy(value = it)) }, translated("Wert"), Modifier.fillMaxWidth(), secret = true)
                    if (ownHeaderLocked(row.name)) BasicText(translated("Den setzt Swiftly selbst."), style = tvText(FORM_SMALL).copy(color = Theme.warning))
                }
                TvRound(places, TvHeaderPlace(row.id, TvHeaderPart.Remove), Glyph.Minus, translated("Entfernen")) {
                    // The focus goes first, then the pair: one that takes the focus with it leaves the remote without a place.
                    val at = rows.indexOfFirst { it.id == row.id }
                    if (at >= 0) scope.launch { places.take(afterRemoval(rows.map { it.id }, at)); rows.removeAll { it.id == row.id } }
                }
            }
        }
    }
    TvFormButton(places, TvHeaderAdd, translated("Header hinzufügen"), Modifier.padding(top = if (rows.isEmpty()) 0.dp else TvSettingsSpec.buttonGap)) {
        // An empty pair is enough.
        val empty = rows.firstOrNull { it.name.isBlank() && it.value.isBlank() }
        val row = empty ?: TvHeaderRow((rows.maxOfOrNull { it.id } ?: 0) + 1).also { rows += it }
        scope.launch { places.take(TvHeaderPlace(row.id, TvHeaderPart.Name)) }
    }
}

/** "Erweitert": the headers of a service in front of the server, closed until someone needs them. */
@Composable
private fun Advanced(places: TvPlaces, rows: SnapshotStateList<TvHeaderRow>) {
    var open by remember { mutableStateOf(rows.isNotEmpty()) }
    Box(Modifier.padding(top = SwiftlyTokens.TV.Spacing.sm.dp).width(TvFormSpec.column), contentAlignment = Alignment.Center) {
        TvPress(places, TvSignInSpot.More, { open = !open }, label = translated("Erweitert"), value = translated(if (open) "An" else "Aus"), scale = 1f) { focused ->
            val ink = if (focused) Theme.reason else Theme.accent
            Row(Modifier.height(TvFormSpec.linkHeight).then(if (focused) Modifier.background(FocusWhite, smoothRoundedShape(SwiftlyTokens.TV.Radius.control.dp)) else Modifier).padding(horizontal = SwiftlyTokens.TV.Spacing.titleGap.dp),
                Arrangement.spacedBy(SwiftlyTokens.TV.Spacing.xs.dp), Alignment.CenterVertically) {
                BasicText(translated("Erweitert"), style = TvType.disc.copy(color = ink))
                Symbol(if (open) Glyph.AngleDown else Glyph.AngleRight, TvSpec.capsuleArrow, color = ink)
            }
        }
    }
    if (open) Column(Modifier.padding(top = SwiftlyTokens.TV.Spacing.sm.dp), horizontalAlignment = Alignment.CenterHorizontally) {
        BasicText(translated("Nur nötig, wenn vor deinem Server noch ein Dienst sitzt, etwa Cloudflare Access, Authelia oder Pangolin. Swiftly schickt die Header nur an diese Adresse."),
                  Modifier.padding(bottom = SwiftlyTokens.TV.Spacing.sm.dp).width(TvFormSpec.column), tvText(FORM_SMALL).copy(color = Theme.fontVeryQuiet))
        TvHeaderFields(places, rows)
    }
}
