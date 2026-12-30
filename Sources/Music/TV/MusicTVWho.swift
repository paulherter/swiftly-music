import SwiftUI
import SwiftlyDesign
import SwiftlyMusicCore

/// **"Wer hört?"** when the app opens with more than one account: the faces in one row over the app's colours, the last
/// listener first in focus, and "Immer fragen" in the corner. Menu stays with the last one.
struct MusicTVWho: View {
    let session: MusicSession
    let close: () -> Void

    @AppStorage(AskWhoListens.key) private var asks = true
    /// The accounts as they stood when the question came: a switch must not reorder the faces.
    @State private var accounts: [AccountRow]
    @State private var entered = false
    @State private var picked = false
    /// The corner's switch stays out of the first focus pass, so the focus begins on the faces.
    @State private var ready = false

    init(session: MusicSession, close: @escaping () -> Void) {
        self.session = session
        self.close = close
        _accounts = State(initialValue: session.accounts.rows.sorted { $0.active && !$1.active })
    }

    /// Once per launch, and never while music already plays.
    @MainActor static func opensAtLaunch() -> Bool {
        #if DEBUG
        if MusicTVProof.asksWho { return true }
        #endif
        return AppCore.shared.nowPlaying.source == nil && AskWhoListens.asks(AppCore.shared.session.accounts.rows)
    }

    var body: some View {
        ZStack(alignment: .top) {
            LaunchGround(out: picked, reduce: Theme.motionReduced, entered: entered)
            VStack(spacing: 0) {
                Text("Wer hört?")
                    .font(Theme.titleLarge)
                    .foregroundStyle(Theme.font)
                    .accessibilityAddTraits(.isHeader)
                    // The pictures start on their own line, whatever height the title's type sets.
                    .frame(height: Self.picturesTop - Self.titleTop, alignment: .top)
                MusicTVPeople(people: people, pick: choose).frame(maxWidth: .infinity)
            }
            .padding(.top, Self.titleTop)
            corner
        }
        .ignoresSafeArea()
        .accessibilityElement(children: .contain)
        .accessibilityAddTraits(.isModal)
        .onExitCommand(perform: close)
        .onAppear {
            entered = true
            Task {
                try? await Task.sleep(for: .seconds(0.9))   // token-lint: allow the Player's picker waits as long
                ready = true
            }
        }
        .tvFocusGuard("music-who", key: entered)
    }

    private static let titleTop: CGFloat = 300   // token-lint: allow drawn title
    private static let picturesTop: CGFloat = 418   // token-lint: allow drawn pictures

    /// The same name on two servers gets the server's name under it.
    private var people: [SwiftlySwitcherPerson] {
        let names = Dictionary(grouping: accounts, by: \.userName)
        let faces = accounts.map { account in
            SwiftlySwitcherPerson(id: account.key, name: account.userName, under: (names[account.userName]?.count ?? 0) > 1 ? account.serverName : nil,
                                  image: account.picture, picture: account.picture.flatMap { ImageCache.shared.image($0) }, active: account.active)
        }
        #if DEBUG
        return faces + MusicTVProof.faces
        #else
        return faces
        #endif
    }

    private var corner: some View {
        Button { asks.toggle() } label: {
            HStack(spacing: SwiftlyTokens.TV.Spacing.md) {
                Text("Immer fragen")
                SwiftlySwitchGlyph(isOn: asks, onFill: Theme.accent, size: .tv)
            }
        }
        .buttonStyle(.tvRow(quiet: true, compact: true))
        .disabled(!ready)
        .accessibilityRepresentation { Toggle(isOn: $asks) { Text("Immer fragen") } }
        // Full width: the section has to lie under the faces, or Down from them finds nothing. Only as high as the row: over the
        // whole screen it covered the faces, and the remote never reached them.
        .frame(maxWidth: .infinity, alignment: .leading)
        .focusSection()
        .padding(.leading, Theme.edgePage)
        .padding(.bottom, Theme.edgeTop)
        .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .bottomLeading)
    }

    private func choose(_ key: String) {
        guard !picked, let account = accounts.first(where: { $0.key == key }) else { return }
        picked = true
        if !account.active { session.switchTo(account: key) }
        close()
    }
}
