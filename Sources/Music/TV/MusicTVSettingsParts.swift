import SwiftUI
import SwiftlyDesign
import SwiftlyMusicCore

/// Measures of the settings on Apple TV (`Music-Gross-2026-12/tveinst.py`, 1920 x 1080). The columns are the Player's (`TVSpec`).
enum MusicTVSettingsSpec {
    /// The page follows the focus of the left column after this rest.
    static let rest: Duration = .milliseconds(200)      // token-lint: allow a waiting time, not a visual value
    static let titleGap: CGFloat = 28                   // token-lint: allow the Player's profile title to its first card
    static let check: CGFloat = 24                      // token-lint: allow as `trailingSymbol` of the app's rows on Apple TV
    static let ring: CGFloat = 28                       // token-lint: allow as large as the glyphs of the row

    // The list over its row
    static let listWidth: CGFloat = 420                 // token-lint: allow drawn list
    static let listInset: CGFloat = 12                  // token-lint: allow drawn list
    static let listMargin: CGFloat = 40                 // token-lint: allow drawn distance to the edges of the screen

    // The question
    static let question = CGSize(width: 800, height: 252)   // token-lint: allow drawn question; a line of text makes it higher
    static let questionInset: CGFloat = 48              // token-lint: allow drawn question
    static let questionLift: CGFloat = 18               // token-lint: allow drawn: a little above the middle
    static let answer: CGFloat = 340                    // token-lint: allow drawn answers
    static let scrim = 0.6
    static let questionTitle = Font.app(size: 40, weight: .bold)   // token-lint: allow drawn question
    static let questionLine = Font.app(size: 28)        // token-lint: allow drawn question

    // Eigene Header
    static let formTop: CGFloat = 120                   // token-lint: allow drawn title of the page
    static let pairGap: CGFloat = 52                    // token-lint: allow drawn distance of two headers
    static let buttonGap: CGFloat = 44                  // token-lint: allow drawn: 690 to 800, less the button
    static let halfGap: CGFloat = 20                    // token-lint: allow drawn: 370, 20, 370
    static var half: CGFloat { (TVSpec.formWidth - halfGap) / 2 }
    static let removeReach: CGFloat = 90                // token-lint: allow the round button stands beside the fields
}

// MARK: - The list over its row

struct MusicTVChoice {
    let spot: MusicTVSettingsSpot
    let names: [String]
    let chosen: Int?
    let pick: (Int) -> Void
}

/// **A list unfolds over the row that opened it**: the chosen value lies on the row and holds the focus; near the edge of the
/// screen the box moves in. Menu closes it without a change.
struct MusicTVChoiceList: View {
    let choice: MusicTVChoice
    /// Where the row begins on the screen.
    let rowTop: CGFloat
    let close: () -> Void
    @State private var shown = false
    @State private var closing = false
    @FocusState private var at: Int?

    private var start: Int { choice.chosen ?? 0 }
    private var height: CGFloat { CGFloat(choice.names.count) * TVSpec.rowsHeight + 2 * MusicTVSettingsSpec.listInset }
    private var top: CGFloat {
        let wished = rowTop - MusicTVSettingsSpec.listInset - CGFloat(start) * TVSpec.rowsHeight
        return max(MusicTVSettingsSpec.listMargin, min(wished, Theme.screenHeight - MusicTVSettingsSpec.listMargin - height))
    }

    var body: some View {
        VStack(spacing: 0) {
            ForEach(choice.names.indices, id: \.self) { index in
                SwiftlyRow(.listEntry, name: choice.names[index], selected: index == choice.chosen) {
                    if index != choice.chosen { choice.pick(index) }
                    leave()
                }
                .focused($at, equals: index)
            }
        }
        .padding(MusicTVSettingsSpec.listInset)
        .frame(width: MusicTVSettingsSpec.listWidth)
        .background(Theme.area, in: RoundedRectangle(cornerRadius: SwiftlyTVLook.card, style: .continuous))
        .focusSection()
        .padding(.top, top)
        .padding(.trailing, Theme.edgePage)
        .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topTrailing)
        .ignoresSafeArea()
        .settingsPanel(shown: shown)
        .defaultFocus($at, start)
        .onExitCommand(perform: leave)
        .task {
            withAnimation(Theme.motion(SwiftlyMotion.quick)) { shown = true }
            await swiftlyTakeFocus(free: { at == nil && !closing }) { at = start }
        }
    }

    private func leave() {
        guard !closing else { return }
        closing = true
        withAnimation(Theme.motion(SwiftlyMotion.quick), completionCriteria: .logicallyComplete) { shown = false } completion: { close() }
    }
}

private extension View {
    /// Fades in and out. Never quite gone: the focus cannot go to something at opacity 0.
    func settingsPanel(shown: Bool) -> some View {
        opacity(shown ? 1 : TVSpec.hiddenFieldOpacity)
            .accessibilityElement(children: .contain)
            .accessibilityAddTraits(.isModal)
    }
}

// MARK: - The question

/// A question over the page. The focus begins on "Abbrechen"; Menu means the same.
struct MusicTVQuestion: View {
    let title: Text
    let line: Text
    let yes: Text
    let answer: (Bool) -> Void
    @State private var shown = false
    @State private var closing = false
    private enum Spot: Hashable { case no, yes }
    @FocusState private var focus: Spot?

    var body: some View {
        ZStack {
            SwiftlyTokens.Colors.baseBlack.color.opacity(MusicTVSettingsSpec.scrim).ignoresSafeArea()
            VStack(spacing: 0) {
                title.font(MusicTVSettingsSpec.questionTitle).foregroundStyle(Theme.font)
                    .accessibilityAddTraits(.isHeader)
                line.font(MusicTVSettingsSpec.questionLine).foregroundStyle(Theme.fontQuiet)
                    .padding(.top, SwiftlyTokens.TV.Spacing.sm)
                Spacer(minLength: SwiftlyTokens.TV.Spacing.xl)
                HStack(spacing: SwiftlyTokens.TV.Spacing.md) {
                    MusicTVFormButton(title: Text("Abbrechen"), width: MusicTVSettingsSpec.answer) { leave(false) }.focused($focus, equals: .no)
                    MusicTVFormButton(title: yes, width: MusicTVSettingsSpec.answer) { leave(true) }.focused($focus, equals: .yes)
                }
                .focusSection()
            }
            .multilineTextAlignment(.center)
            .padding(MusicTVSettingsSpec.questionInset)
            .frame(width: MusicTVSettingsSpec.question.width)
            .frame(minHeight: MusicTVSettingsSpec.question.height)
            .fixedSize(horizontal: false, vertical: true)
            .background(Theme.area, in: RoundedRectangle(cornerRadius: SwiftlyTVLook.card, style: .continuous))
            .offset(y: -MusicTVSettingsSpec.questionLift)
        }
        .settingsPanel(shown: shown)
        .defaultFocus($focus, .no)
        .onExitCommand { leave(false) }
        .task {
            withAnimation(Theme.motion(SwiftlyMotion.quick)) { shown = true }
            await swiftlyTakeFocus(free: { focus == nil && !closing }) { focus = .no }
        }
    }

    private func leave(_ sure: Bool) {
        guard !closing else { return }
        closing = true
        withAnimation(Theme.motion(SwiftlyMotion.quick), completionCriteria: .logicallyComplete) { shown = false } completion: { answer(sure) }
    }
}

// MARK: - Signing in from the settings

/// "Konto hinzufügen" begins at the address of the server in use, "Server hinzufügen" at the choice of a service. Goes away by
/// itself once the account is there.
struct MusicTVAddAccount: View {
    let model: SignInModel
    var preset = ""
    let close: () -> Void

    var body: some View {
        MusicTVSignInFlow(model: model, preset: preset, leave: close)
            .onAppear { model.reset() }
            // Left on the way: nothing goes on waiting for a code or a server.
            .onDisappear { if model.view.step != .signedIn { model.reset() } }
            .onChange(of: model.view.step) { _, step in if step == .signedIn { close() } }
    }
}

/// "Neu anmelden": the password of the account in use, on the page that also stands there when a sign-in ran out.
struct MusicTVSignInRenew: View {
    let model: SignInModel
    let account: AccountRow
    let close: () -> Void

    var body: some View {
        MusicTVSignInExpired(run: SignInAgainRun(model: model, account: account), otherTitle: "Abbrechen", other: close)
            .onExitCommand(perform: close)
            .onDisappear { if model.view.step != .signedIn { model.reset() } }
            .onChange(of: model.view.step) { _, step in if step == .signedIn { close() } }
    }
}

// MARK: - Quick Connect for another device

/// The six digits another device shows, approved with this account. The settings behind it keep watching the model.
struct MusicTVApprovePage: View {
    let model: DeviceApprovalModel
    let close: () -> Void
    @State private var code = ""
    private enum Spot: Hashable { case code, send }
    @FocusState private var focus: Spot?

    private var view: DeviceApprovalView { model.view }
    private var busy: Bool { view.step == .sending }

    var body: some View {
        ScrollView {
            VStack(spacing: 0) {
                SwiftlyLoginTitle(title: view.title, line: view.hint, look: .app).frame(maxWidth: TVSpec.messageWidth)
                InputField(placeholder: LocalizedStringKey(view.codeLabel), text: $code, content: .oneTimeCode, completion: send)
                    .focused($focus, equals: .code)
                    .frame(width: TVSpec.formWidth)
                    .padding(.top, SwiftlyTokens.TV.Spacing.xl)
                MusicTVSignInError(text: view.error)
                if let done = view.done {
                    Text(verbatim: done).font(Theme.small).foregroundStyle(Theme.accent).padding(.top, SwiftlyTokens.TV.Spacing.sm)
                }
                MusicTVFormButton(title: Text(verbatim: view.buttonLabel), busy: busy, action: send)
                    .focused($focus, equals: .send)
                    .padding(.top, SwiftlyTokens.TV.Spacing.lg)
                MusicTVFormButton(title: Text("Zurück"), action: close).padding(.top, SwiftlyTokens.TV.Spacing.sm)
            }
            .frame(width: TVSpec.messageWidth)
            .padding(.top, MusicTVSignInSpec.topCode)
            .frame(maxWidth: .infinity)
        }
        .scrollClipDisabled()
        .ignoresSafeArea()
        .defaultFocus($focus, .code)
        .tvFocusStart()
        .onExitCommand(perform: close)
        .onAppear { model.load() }
        .onChange(of: view.error) { _, line in
            guard let line else { return }
            AccessibilityNotification.Announcement(line).post()
            focus = .code
        }
        .task(id: view.step) {
            guard view.step == .approved else { return }
            if let line = view.done { AccessibilityNotification.Announcement(line).post() }
            guard (try? await Task.sleep(for: .seconds(2))) != nil else { return }   // token-lint: allow as on the iPhone, long enough to read
            close()
        }
    }

    /// The buttons stay in reach while nothing can be sent, so the focus never loses its place.
    private func send() {
        let digits = code.filter(\.isNumber)
        guard !busy, view.step != .approved else { return }
        guard digits.count >= 4 else { focus = .code; return }
        model.submit(code: digits)
    }
}

// MARK: - Eigene Header

/// The headers of one account's server. Values are credentials: shown as dots, given to the core and nowhere else.
struct MusicTVHeadersPage: View {
    let session: MusicSession
    let account: String
    let close: () -> Void
    @State private var rows: [HeaderRow]
    /// What the core has, for "nothing changed".
    private let kept: [HeaderRow]
    private enum Spot: Hashable { case name(UUID), value(UUID), remove(UUID), add, save, back }
    @FocusState private var focus: Spot?
    private let first: UUID

    init(session: MusicSession, account: String, close: @escaping () -> Void) {
        self.session = session
        self.account = account
        self.close = close
        let kept = session.ownHeaders(account: account).map { HeaderRow(name: $0.name, value: $0.value) }
        let empty = HeaderRow()
        self.kept = kept
        first = empty.id
        _rows = State(initialValue: kept + [empty])
    }

    var body: some View {
        ScrollView {
            VStack(spacing: 0) {
                Text("Eigene Header").font(Theme.titleLarge).foregroundStyle(Theme.font).accessibilityAddTraits(.isHeader)
                VStack(spacing: MusicTVSettingsSpec.pairGap) {
                    ForEach($rows) { $row in pair($row) }
                }
                .padding(.top, SwiftlyTokens.TV.Spacing.xl + SwiftlyTokens.TV.Spacing.md)
                MusicTVFormButton(title: Text("Header hinzufügen"), action: add)
                    .focused($focus, equals: .add)
                    .padding(.top, MusicTVSettingsSpec.buttonGap)
                HStack(spacing: MusicTVSettingsSpec.halfGap) {
                    MusicTVFormButton(title: Text("Sichern"), width: MusicTVSettingsSpec.half, action: save)
                        .focused($focus, equals: .save)
                        .disabled(!savable)
                    MusicTVFormButton(title: Text("Zurück"), width: MusicTVSettingsSpec.half, action: close)
                        .focused($focus, equals: .back)
                }
                .focusSection()
                .padding(.top, MusicTVSettingsSpec.buttonGap)
            }
            .frame(width: TVSpec.formWidth)
            .padding(.top, MusicTVSettingsSpec.formTop)
            .padding(.bottom, Theme.edgeTop)
            .frame(maxWidth: .infinity)
        }
        .scrollClipDisabled()
        .ignoresSafeArea()
        .defaultFocus($focus, .name(first))
        .tvFocusStart()
        .onExitCommand(perform: close)
    }

    private func pair(_ row: Binding<HeaderRow>) -> some View {
        let id = row.wrappedValue.id
        return VStack(alignment: .leading, spacing: SwiftlyTokens.TV.Spacing.sm) {
            InputField(placeholder: "Name", text: row.name).focused($focus, equals: .name(id))
            InputField(placeholder: "Wert", text: row.value, safe: true).focused($focus, equals: .value(id))
            if row.wrappedValue.locked {
                Text("Den setzt Swiftly selbst.").font(Theme.small).foregroundStyle(Theme.warning)
            }
        }
        .overlay(alignment: .trailing) {
            Button { remove(id) } label: { Image(icon: "minus") }
                .buttonStyle(.tv(onlySymbol: true))
                .accessibilityLabel(Text("Entfernen"))
                .focused($focus, equals: .remove(id))
                .offset(x: MusicTVSettingsSpec.removeReach)
        }
        .focusSection()
    }

    // MARK: Steps

    private static func blank(_ text: String) -> Bool { text.trimmingCharacters(in: .whitespaces).isEmpty }

    /// Something changed, and no header is half written or one Swiftly sets itself. Empty pairs simply do not count.
    private var savable: Bool {
        rows.headers != kept.headers && rows.allSatisfy { !$0.locked && Self.blank($0.name) == Self.blank($0.value) }
    }

    private func save() {
        guard savable else { return }
        session.setOwnHeaders(rows.headers.map { SwiftlyMusicCore.OwnHeader(name: $0.name, value: $0.value) }, account: account)
        close()
    }

    private func add() {
        // An empty pair is enough.
        if let empty = rows.first(where: { Self.blank($0.name) && Self.blank($0.value) }) { focus = .name(empty.id); return }
        let row = HeaderRow()
        rows.append(row)
        Task { @MainActor in await swiftlyTakeFocus(free: { focus != .name(row.id) && rows.contains { $0.id == row.id } }) { focus = .name(row.id) } }
    }

    /// The focus goes to a neighbour first, then the pair goes: a pair that takes the focus with it leaves the remote without a place.
    private func remove(_ id: UUID) {
        guard let index = rows.firstIndex(where: { $0.id == id }) else { return }
        let next = index + 1 < rows.count ? index + 1 : index - 1
        focus = next >= 0 ? .remove(rows[next].id) : .add
        Task { @MainActor in
            try? await Task.sleep(for: .milliseconds(100))   // token-lint: allow a waiting time, not a visual value
            rows.removeAll { $0.id == id }
        }
    }
}
