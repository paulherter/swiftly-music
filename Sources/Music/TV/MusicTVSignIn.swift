import SwiftUI
import SwiftlyDesign
import SwiftlyMusicCore

/// **Sign-in on Apple TV**, on the same `SignInModel` as the iPhone: the core's step decides which page stands and brings the
/// words. One press for everything but an address, a name or a password; Menu goes one step back, on the first page it leaves
/// the app. When the server refused the stored sign-in, only the password is asked (`MusicTVSignInExpired`).
struct MusicTVSignIn: View {
    let session: MusicSession
    /// The account whose sign-in ran out; "Anderes Konto" lets go of it.
    @State private var known: AccountRow?

    init(session: MusicSession) {
        self.session = session
        _known = State(initialValue: session.accounts.rows.first { $0.active && $0.expired })
    }

    var body: some View {
        ZStack {
            if let known {
                MusicTVSignInExpired(run: SignInAgainRun(model: session.signIn, account: known)) {
                    session.signIn.reset()
                    self.known = nil
                }
                .transition(.opacity)
            } else {
                MusicTVSignInFlow(model: session.signIn).transition(.opacity)
            }
        }
        .animation(Theme.reveal, value: known)
    }
}

/// The pages from the service to the password. In the settings ("Konto hinzufügen", "Server hinzufügen") it stands in a cover:
/// `preset` is the address it begins with, and `leave` closes it from its first page.
struct MusicTVSignInFlow: View {
    let model: SignInModel
    var preset = ""
    var leave: (() -> Void)?

    @State private var address: String
    @State private var headers: [HeaderRow] = []
    @State private var name = ""
    @State private var password = ""
    /// The first page is left: a tile was pressed, or an address is known.
    @State private var typing: Bool
    @State private var picked: MusicService?
    /// "Andere Person": the name is typed although the server lists people.
    @State private var other = false
    @FocusState private var focus: Spot?

    private enum Spot: Hashable { case service(String), typeAddress, address, primary, second, third, name, password }
    private enum Page: Hashable { case services, address, moved, people, name, password, code }

    init(model: SignInModel, preset: String = "", leave: (() -> Void)? = nil) {
        self.model = model
        self.preset = preset
        self.leave = leave
        _address = State(initialValue: preset)
        _typing = State(initialValue: !preset.isEmpty)
    }

    private var view: SignInView { model.view }

    private var page: Page {
        switch view.step {
        case .quickConnect: .code
        case .moved: .moved
        case .address, .detecting: typing ? .address : .services
        case .credentials, .signingIn, .signedIn:
            if view.people.isEmpty || other { .name } else if view.chosenName != nil { .password } else { .people }
        }
    }

    var body: some View {
        ZStack {
            LookGlowLayer(glow: page == .services ? .bright : .soft).ignoresSafeArea()
            pages.id(page).transition(.opacity).tvFocusStart()
        }
        .animation(Theme.reveal, value: page)
        .onExitCommand(perform: back)
        .onAppear {
            guard preset.isEmpty, !view.address.isEmpty, view.step != .signedIn else { return }
            address = view.address
            typing = true
        }
        .onChange(of: view.step) { old, step in
            // Another server: what was typed for the last one is gone.
            if step == .credentials, old == .detecting { name = ""; password = ""; other = false }
        }
        .onChange(of: view.chosenName) { old, chosen in
            password = ""
            if let chosen { name = chosen } else if name == old { name = "" }
        }
        // After a failure the remote stands on what is needed next: "Nochmal", or the password.
        .onChange(of: view.busy) { was, busy in
            guard was, !busy, view.error != nil else { return }
            focus = page == .address ? .primary : .password
        }
    }

    @ViewBuilder private var pages: some View {
        switch page {
        case .services: servicesPage
        case .address: addressPage
        case .moved: movedPage
        case .people: peoplePage
        case .name: namePage
        case .password: passwordPage
        case .code:
            if let quick = view.quickConnect {
                MusicTVSignInCode(quick: quick, again: model.startQuickConnect, back: model.cancelQuickConnect)
            }
        }
    }

    /// One step back; from the first page to where the flow was opened, or `nil`: Menu leaves the app.
    private var back: (() -> Void)? {
        switch page {
        case .services: leave
        case .address:
            if let leave, !preset.isEmpty { leave } else { { if view.busy { model.reset() }; picked = nil; typing = false } }
        case .moved, .people: { model.changeAddress(); typing = true }
        case .name:
            if view.people.isEmpty || view.busy { { model.changeAddress(); typing = true } } else { { other = false; name = ""; password = "" } }
        case .password:
            { if let chosen = view.people.first(where: \.chosen) { model.choosePerson(chosen.id) } }   // a second press lets go
        case .code: model.cancelQuickConnect
        }
    }

    // MARK: Pages

    private var servicesPage: some View {
        MusicTVForm(title: String(localized: "Welchen Server hast du?"), gap: MusicTVSignInSpec.servicesTitle) {
            AppIconMark(height: MusicTVSignInSpec.icon).padding(.bottom, MusicTVSignInSpec.servicesIconLift)
        } content: {
            HStack(spacing: SwiftlyTokens.TV.Spacing.tileGap) {
                ForEach(view.services, id: \.service) { row in
                    Button { picked = row.service; typing = true } label: {
                        ServiceMark(service: row.service, scale: MusicTVSignInSpec.markInTile)
                            .frame(width: MusicTVSignInSpec.tile.width, height: MusicTVSignInSpec.tile.height)
                    }
                    .buttonStyle(MusicTVServiceTile())
                    .accessibilityIdentifier(row.service.identifier)
                }
            }
            .padding(.top, MusicTVSignInSpec.servicesTiles)
            .focusSection()
            Button("Adresse eingeben") { typing = true }
                .buttonStyle(.tv())
                .padding(.top, MusicTVSignInSpec.servicesButton)
        }
    }

    private var addressPage: some View {
        MusicTVForm(title: String(localized: "Wo steht dein Server?")) {
            if let picked { ServiceMark(service: picked, scale: MusicTVSignInSpec.markOnPage) } else { AppIconMark(height: MusicTVSignInSpec.icon) }
        } content: {
            InputField(placeholder: LocalizedStringKey(view.addressPlaceholder), text: $address, content: .URL, icon: "globe", completion: connect)
                .focused($focus, equals: .address)
                .disabled(view.busy)
                .accessibilityLabel(Text(verbatim: view.addressLabel))
                .padding(.top, MusicTVSignInSpec.wide)
            MusicTVSignInError(text: view.error)
            TVAdvanced(rows: $headers, quiet: true)
                .disabled(view.busy)
                .padding(.top, SwiftlyTokens.TV.Spacing.sm)
            primary(Text(view.error == nil ? "Weiter" : "Nochmal"), locked: blank(address), action: connect)
                .padding(.top, SwiftlyTokens.TV.Spacing.sm)
        }
        .defaultFocus($focus, .address)
    }

    private var movedPage: some View {
        MusicTVForm(title: view.title, line: view.subtitle) {
            if let picked { ServiceMark(service: picked, scale: MusicTVSignInSpec.markOnPage) }
        } content: {
            primary(Text(verbatim: view.primaryLabel)) { model.answerMove(true) }.padding(.top, SwiftlyTokens.TV.Spacing.xl)
            changeAddress
        }
        .defaultFocus($focus, .primary)
    }

    private var peoplePage: some View {
        MusicTVForm(title: view.peopleTitle ?? view.title, top: MusicTVSignInSpec.topPeople) {
            if let service = view.service { ServiceMark(service: service, scale: MusicTVSignInSpec.markOnPage) }
        } content: {
            MusicTVPeople(people: view.people.map { SwiftlySwitcherPerson(id: $0.id, name: $0.name, image: $0.imageUrl.flatMap(URL.init(string:))) },
                          other: { other = true }, pick: model.choosePerson)
                .padding(.top, MusicTVSignInSpec.wide)
            if let label = view.quickConnectLabel {
                Button { model.startQuickConnect() } label: { Text(verbatim: label) }
                    .buttonStyle(.tv())
                    .padding(.top, MusicTVSignInSpec.wide)
            }
            MusicTVSignInError(text: view.error)
        }
        .disabled(view.busy)
    }

    private var namePage: some View {
        MusicTVForm(title: view.serverName ?? view.title) {
            if let service = view.service { ServiceMark(service: service, scale: MusicTVSignInSpec.markOnPage) }
        } content: {
            InputField(placeholder: LocalizedStringKey(view.nameLabel), text: $name, content: .username, icon: "person.crop.circle") { focus = .password }
                .focused($focus, equals: .name)
                .disabled(view.busy)
                .padding(.top, MusicTVSignInSpec.wide)
            passwordField.padding(.top, SwiftlyTokens.TV.Spacing.sm)
            MusicTVSignInError(text: view.error)
            primary(Text("Anmelden"), locked: blank(name), action: signIn).padding(.top, SwiftlyTokens.TV.Spacing.lg)
            quickConnect
            changeAddress
        }
        .defaultFocus($focus, .name)
    }

    private var passwordPage: some View {
        MusicTVForm(title: view.chosenName ?? name) {
            SwiftlyLoginAvatar(name: name, image: view.people.first(where: \.chosen)?.imageUrl, size: MusicTVSignInSpec.slot, look: .app)
        } content: {
            passwordField.padding(.top, MusicTVSignInSpec.wide)
            MusicTVSignInError(text: view.error)
            primary(Text("Anmelden"), action: signIn).padding(.top, SwiftlyTokens.TV.Spacing.lg)
            quickConnect
        }
        .defaultFocus($focus, .password)
    }

    // MARK: Parts

    private var passwordField: some View {
        InputField(placeholder: LocalizedStringKey(view.passwordLabel), text: $password, safe: true, content: .password, icon: "lock", completion: signIn)
            .focused($focus, equals: .password)
            .disabled(view.busy)
    }

    private func primary(_ title: Text, locked: Bool = false, action: @escaping () -> Void) -> some View {
        MusicTVFormButton(title: title, busy: view.busy, action: action).focused($focus, equals: .primary).disabled(locked)
    }

    @ViewBuilder private var quickConnect: some View {
        if let label = view.quickConnectLabel {
            MusicTVFormButton(title: Text(verbatim: label)) { model.startQuickConnect() }
                .focused($focus, equals: .second)
                .disabled(view.busy)
                .padding(.top, SwiftlyTokens.TV.Spacing.sm)
        }
    }

    @ViewBuilder private var changeAddress: some View {
        if let label = view.changeAddressLabel {
            MusicTVFormButton(title: Text(verbatim: label)) { model.changeAddress(); typing = true }
                .focused($focus, equals: .third)
                .disabled(view.busy)
                .padding(.top, SwiftlyTokens.TV.Spacing.sm)
        }
    }

    // MARK: Steps

    private func blank(_ text: String) -> Bool { text.trimmingCharacters(in: .whitespaces).isEmpty }

    private func connect() {
        guard !blank(address), !view.busy else { return }
        // Header values are credentials: they go to the core and nowhere else.
        model.submitAddress(address, headers: headers.headers.map { SwiftlyMusicCore.OwnHeader(name: $0.name, value: $0.value) })
    }

    private func signIn() {
        guard !view.busy else { return }
        if blank(name) { focus = .name; return }
        model.submitCredentials(name: name, password: password)
    }
}

/// **"Melde dich neu an"**: who and where are known, only the password is missing.
struct MusicTVSignInExpired: View {
    @State var run: SignInAgainRun
    var otherTitle: LocalizedStringKey = "Anderes Konto"
    /// "Anderes Konto": the whole sign-in from the start. In the settings the way back.
    let other: () -> Void
    private enum Spot: Hashable { case password, primary }
    @FocusState private var focus: Spot?

    private var view: SignInView { run.model.view }

    var body: some View {
        ZStack {
            LookGlowLayer(glow: .soft).ignoresSafeArea()
            if view.step == .quickConnect, let quick = view.quickConnect {
                MusicTVSignInCode(quick: quick, again: run.model.startQuickConnect, back: run.model.cancelQuickConnect)
                    .onExitCommand(perform: run.model.cancelQuickConnect)
                    .tvFocusStart()
                    .transition(.opacity)
            } else {
                form.tvFocusStart().transition(.opacity)
            }
        }
        .animation(Theme.reveal, value: view.step == .quickConnect)
        .onAppear { run.begin() }
        .onChange(of: view.step) { run.moved() }
        .onChange(of: view.error) { _, error in
            run.moved()
            if error != nil { focus = .password }
        }
    }

    private var form: some View {
        MusicTVForm(title: view.step == .moved ? view.title : String(localized: "Melde dich neu an"),
                    line: view.step == .moved ? view.subtitle : "\(run.account.userName) · \(run.account.serverName)",
                    top: MusicTVSignInSpec.topExpired) {
            SwiftlyLoginAvatar(name: run.account.userName, image: run.account.imageUrl, size: MusicTVSignInSpec.slot, look: .app)
        } content: {
            if view.step == .moved {
                MusicTVFormButton(title: Text(verbatim: view.primaryLabel)) { run.model.answerMove(true) }
                    .focused($focus, equals: .primary)
                    .padding(.top, SwiftlyTokens.TV.Spacing.xl)
            } else {
                InputField(placeholder: LocalizedStringKey(view.passwordLabel), text: $run.password, safe: true, content: .password, icon: "lock",
                           completion: run.signIn)
                    .focused($focus, equals: .password)
                    .disabled(run.busy)
                    .padding(.top, SwiftlyTokens.TV.Spacing.xl)
                MusicTVSignInError(text: view.error)
                MusicTVFormButton(title: Text("Anmelden"), busy: run.busy, action: run.signIn)
                    .focused($focus, equals: .primary)
                    .padding(.top, SwiftlyTokens.TV.Spacing.lg)
                if let label = run.quickConnectLabel {
                    MusicTVFormButton(title: Text(verbatim: label)) { run.model.startQuickConnect() }
                        .disabled(run.busy)
                        .padding(.top, SwiftlyTokens.TV.Spacing.sm)
                }
            }
            MusicTVFormButton(title: Text(otherTitle), action: other).padding(.top, SwiftlyTokens.TV.Spacing.sm)
        }
        .defaultFocus($focus, .password)
    }
}
