import JellyfinKit
import SwiftUI
import SwiftlyDesign
import SwiftlyMusicCore

/// **Sign-in on `SignInModel`**, page by page as in Swiftly Player: which server, its address, who listens, the password, or
/// a Quick Connect code. The core's step decides which page stands; only what the core does not know (a tile was tapped,
/// "Andere Person") is kept here. One page fades into the next (`Theme.reveal`).
struct SignInScreen: View {
    let model: SignInModel
    /// An address that is known before anything was typed (adding a person to the server in use).
    var preset = ""
    /// The way out from the first page (adding an account, signing in again); `nil` on the first start.
    var leave: (() -> Void)?

    @State private var address = ""
    /// What went to the server last: the field stays open meanwhile, and a newer address in it is not written over.
    @State private var sentAddress = ""
    @State private var headers: [HeaderRow] = []
    @State private var name = ""
    @State private var password = ""
    /// The first page is left: a tile was tapped, or an address is already known.
    @State private var typing = false
    @State private var picked: MusicService?
    /// "Andere Person": the name is typed although the server lists people.
    @State private var other = false
    /// Counts the failures; the field shakes once for each.
    @State private var shake: UInt32 = 0
    @State private var jumpPassword = 0
    @State private var jumpName = 0
    @Environment(\.horizontalSizeClass) private var sizeClass
    @Environment(\.signInColumn) private var column
    /// The way out of a page whose server is known (another person, in the settings of iPad and Mac).
    private var out: (() -> Void)? { column?.knownServer == true ? leave : nil }

    private var view: SignInView { model.view }

    /// The known server was asked by itself and has not answered yet.
    private var waiting: Bool { column?.knownServer == true && !answered && view.error == nil }
    @State private var answered = false

    private enum Page: Equatable { case waiting, services, address, moved, people, name, password, code }

    private var page: Page {
        switch view.step {
        case .quickConnect: .code
        case .moved: .moved
        case .address, .detecting: waiting ? .waiting : typing ? .address : .services
        case .credentials, .signingIn, .signedIn:
            if view.people.isEmpty || other { .name }
            else if view.chosenName != nil { .password }
            // Someone who already types a name keeps the field when the people arrive late.
            else { name.isEmpty ? .people : .name }
        }
    }

    var body: some View {
        ZStack {
            Theme.reason.ignoresSafeArea()
            pages.transition(.opacity)
        }
        .animation(Theme.reveal, value: page)
        .environment(\.signInService, view.service ?? picked)
        .onAppear { arrive() }
        .onChange(of: view.step) { old, step in
            if old == .detecting || step == .credentials || step == .moved { answered = true }
            if step == .address, old != .detecting || address == sentAddress { arrive() }
            // Another server: what was typed for the last one is gone.
            if step == .credentials, old == .detecting { name = ""; password = ""; other = false }
        }
        .onChange(of: view.chosenName) { old, chosen in
            password = ""
            if let chosen { name = chosen } else if name == old { name = "" }
        }
        .onChange(of: view.busy) { was, busy in
            guard was, !busy, view.error != nil else { return }
            shake += 1
            SwiftlyHaptics.error()   // with the shake, on the same frame
            if page == .name || page == .password { jumpPassword += 1 }
        }
    }

    /// A remembered address skips the first page; a fresh install starts on it.
    private func arrive() {
        let known = view.address.isEmpty ? (address.isEmpty ? preset : "") : view.address
        guard !known.isEmpty, view.step != .signedIn else { return }
        address = known
        typing = true
    }

    @ViewBuilder private var pages: some View {
        switch page {
        case .waiting:
            SignInForm(back: leave) {
                SignInSlot { SignInServiceMark() }
                SwiftlyLoginTitle(title: String(localized: "Wer kommt dazu?"), look: .app).padding(.top, SwiftlyTokens.Spacing.blockGap)
                SwiftlySpinner().padding(.top, SwiftlyTokens.Spacing.cardGap)
            } dock: {
                EmptyView()
            }
        case .services:
            ServicePickPage(services: view.services, leave: leave) { picked = $0; typing = true }
        case .address: addressPage
        case .moved: movedPage
        case .people:
            SignInPeoplePage(view: view, back: { if let out { out() } else { model.changeAddress() } }, choose: model.choosePerson,
                             other: { other = true }, quickConnect: model.startQuickConnect)
        case .name: namePage
        case .password: passwordPage
        case .code:
            if let quick = view.quickConnect {
                SignInCodePage(quick: quick, back: model.cancelQuickConnect, again: model.startQuickConnect)
            }
        }
    }

    // MARK: Pages

    private var addressPage: some View {
        SignInForm(back: backFromAddress) {
            SignInSlot { if let picked { ServiceMark(service: picked) } else { AppIconMark(height: 72) } }   // token-lint: allow the Player's first page
            SwiftlyLoginTitle(title: String(localized: "Wo steht dein Server?"), look: .app).padding(.top, SwiftlyTokens.Spacing.blockGap)
            // Not locked while the server is asked: a disabled field drops the keyboard, and a wrong address is typed again.
            field($address, icon: "globe", placeholder: example, address: true, submit: connect)
                .accessibilityLabel(Text(verbatim: view.addressLabel))
                .signInFirstField()
                .padding(.top, SwiftlyTokens.Spacing.cardGap)
                .swiftlyShake(on: shake)
            AdvancedSection(rows: $headers).padding(.top, SwiftlyTokens.Spacing.sm).disabled(view.busy)
            SwiftlyLoginText(view.error, role: .error, look: .app)
        } dock: {
            // Fixed word: the core's label changes to "Verbinde…" while the button already shows its ring.
            primary(Text(SignInWide.on(sizeClass) && view.error != nil ? "Nochmal" : "Weiter"), locked: blank(address), action: connect)
        }
    }

    /// What an address looks like, named after the service whose tile was tapped.
    private var example: String {
        picked == .jellyfin ? String(localized: "jellyfin.beispiel.de") : String(localized: "musik.beispiel.de")
    }

    private var movedPage: some View {
        SignInForm(back: model.changeAddress) {
            SignInSlot { if let picked { ServiceMark(service: picked) } }
            SwiftlyLoginTitle(title: view.title, line: view.subtitle, look: .app).padding(.top, SwiftlyTokens.Spacing.blockGap)
        } dock: {
            SignInButtons {
                primary(Text(verbatim: view.primaryLabel)) { model.answerMove(true) }
            } links: {
                changeAddress
            }
        }
    }

    private var namePage: some View {
        SignInForm(back: backFromName) {
            SignInSlot { if let service = view.service { ServiceMark(service: service) } }
            SwiftlyLoginTitle(title: view.serverName ?? view.title, line: view.subtitle, look: .app)
                .padding(.top, SwiftlyTokens.Spacing.blockGap)
            Group {
                SwiftlyField(text: $name, icon: Image(icon: "person.crop.circle", size: 17), placeholder: Text(verbatim: view.nameLabel),   // token-lint: allow the Player's field glyphs
                             kind: .username, focusRequest: jumpName, submitLabel: .next) { jumpPassword += 1 }
                    .appParts()
                    .signInFirstField()
                    .padding(.top, SwiftlyTokens.Spacing.cardGap)
                passwordField.padding(.top, SwiftlyTokens.Spacing.md)
            }
            .disabled(view.busy)
            SwiftlyLoginText(view.error, role: .error, look: .app)
            quickLink
        } dock: {
            SignInButtons {
                primary(Text("Anmelden"), locked: blank(name), action: signIn)
            } links: {
                changeAddress
            }
        }
    }

    private var passwordPage: some View {
        SignInForm(back: backToPeople) {
            SignInSlot {
                SwiftlyLoginAvatar(name: name, image: view.people.first(where: \.chosen)?.imageUrl, size: 112, look: .app)   // token-lint: allow the Player's password page
            }
            SwiftlyLoginTitle(title: view.chosenName, look: .app).padding(.top, SwiftlyTokens.Spacing.blockGap)
            passwordField.disabled(view.busy).signInFirstField().padding(.top, SwiftlyTokens.Spacing.xl)
            SwiftlyLoginText(view.error, role: .error, look: .app)
            quickLink
        } dock: {
            primary(Text("Anmelden"), action: signIn)
        }
    }

    // MARK: Parts

    private var passwordField: some View {
        field($password, icon: "lock", placeholder: view.passwordLabel, secret: true, focus: jumpPassword, submit: signIn)
            .swiftlyShake(on: shake)
    }

    @ViewBuilder private var quickLink: some View {
        if let label = view.quickConnectLabel {
            SignInLink(title: Text(verbatim: label), accent: true) { model.startQuickConnect() }
                .disabled(view.busy)
                .padding(.top, SwiftlyTokens.Spacing.sm)
        }
    }

    @ViewBuilder private var changeAddress: some View {
        if let label = view.changeAddressLabel {
            SignInLink(title: Text(verbatim: label)) { model.changeAddress() }.disabled(view.busy)
        }
    }

    private func primary(_ title: Text, locked: Bool = false, action: @escaping () -> Void) -> some View {
        Button(action: action) { title }
            .buttonStyle(.primary(loading: view.busy))
            .disabled(locked || view.busy)
    }

    /// The Player's sign-in field; the words come from the core.
    private func field(_ text: Binding<String>, icon: String, placeholder: String, secret: Bool = false, address: Bool = false,
                       focus: Int = 0, submit: @escaping () -> Void) -> some View {
        SwiftlyField(text: text, icon: Image(icon: icon, size: 17), placeholder: Text(verbatim: placeholder), secret: secret,   // token-lint: allow the Player's field glyphs
                     eye: Image(icon: "eye", size: 17), eyeOff: Image(icon: "eye.slash", size: 17),   // token-lint: allow the Player's field glyphs
                     showLabel: Text("Passwort zeigen"), hideLabel: Text("Passwort verbergen"),
                     kind: secret ? .password : .plain, address: address, focusRequest: focus, onSubmit: submit)
            .appParts()
    }

    // MARK: Steps

    private func blank(_ text: String) -> Bool { text.trimmingCharacters(in: .whitespaces).isEmpty }

    private func connect() {
        guard !blank(address), !view.busy else { return }
        sentAddress = address
        // Header values are credentials: they go to the core and nowhere else.
        model.submitAddress(address, headers: headers.headers.map { SwiftlyMusicCore.OwnHeader(name: $0.name, value: $0.value) })
    }

    private func signIn() {
        guard !view.busy else { return }
        if blank(name) { jumpName += 1; return }
        model.submitCredentials(name: name, password: password)
    }

    /// A server that is still being asked is left alone: its answer finds the model back at the start.
    private func backFromAddress() {
        if view.busy { model.reset() }
        if let out { return out() }
        picked = nil
        typing = false
    }

    private func backFromName() {
        if view.people.isEmpty, let out { return out() }
        if view.people.isEmpty || view.busy { model.reset(); typing = true } else { other = false; name = ""; password = "" }
    }

    private func backToPeople() {
        if view.busy { model.reset(); typing = true; return }
        guard let chosen = view.people.first(where: \.chosen) else { return }
        model.choosePerson(chosen.id)   // a second tap on the same person lets go
    }
}
