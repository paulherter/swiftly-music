import SwiftlyMusicCore
import SwiftUI

/// **Nothing stored and nothing to be fetched.** The core calls that "Kein Netz" also when only the server is away; the device
/// knows better (as `OfflineMessage` on the iPhone).
@MainActor
enum OfflineWords {
    static func title(_ core: String) -> String {
        AppCore.shared.session.online ? String(localized: "Server ist abgetaucht") : core
    }

    static var symbol: String { AppCore.shared.session.online ? "wifi.exclamationmark" : "wifi.slash" }
}

extension View {
    /// The server's return, told once for the whole app (`ServerReturn`): when this page's outage ends, the covers that failed
    /// meanwhile load again and the other pages that still say "Server ist abgetaucht" ask again. On the page itself, not in the
    /// notice, which a lazy list drops once it is scrolled away. `loaded`: the page stands on content. `failed`: it never got
    /// any and says so ("Kein Netz"), which is an outage as well.
    func followsServerReturn(outage: String?, loaded: Bool, failed: Bool = false, retry: @escaping () -> Void) -> some View {
        modifier(FollowsServerReturn(page: OutageMemory.Page(silent: outage != nil || failed, loaded: loaded), retry: retry))
    }

    /// While `waits` and someone looks at the page: asks the active server now and then whether it is there (`KnocksAtServer`).
    /// `answered` says whether to go on asking.
    func knocksAtServer(while waits: Bool, answered: @escaping @MainActor () -> Bool) -> some View {
        modifier(KnocksAtServer(silent: waits, answered: answered))
    }

    /// The search without a server: a search that failed asks again, and genres that could not come are fetched.
    func followsServerReturn(search model: SearchModel) -> some View {
        modifier(SearchFollowsServerReturn(model: model))
    }
}

private struct SearchFollowsServerReturn: ViewModifier {
    let model: SearchModel

    /// No genres: the server may be away, or the library has none. Its first answer settles that.
    private var waits: Bool {
        switch model.view.screen {
        case .failed: true
        case .idle(_, _, _, _, let genres, let loading): genres.isEmpty && !loading
        default: false
        }
    }

    func body(content: Content) -> some View {
        content
            .onChange(of: ServerReturn.shared.round) {
                switch model.view.screen {
                case .failed, .offline: model.retry()
                case .idle(_, _, _, _, let genres, _) where genres.isEmpty: model.load()
                default: break
                }
            }
            .knocksAtServer(while: waits) { false }
    }
}

private struct FollowsServerReturn: ViewModifier {
    let page: OutageMemory.Page
    let retry: () -> Void
    @State private var memory = OutageMemory()
    /// When this page last asked by itself: a server that breaks off some requests and answers others "returns" all the time.
    @State private var asked = Date.distantPast

    func body(content: Content) -> some View {
        content
            .onChange(of: page, initial: true) {
                if memory.returned(page, online: AppCore.shared.session.online) { ServerReturn.shared.happened() }
            }
            .onChange(of: ServerReturn.shared.round) { again() }
            // Nobody else may be asking: the page is all there and only waits (artist, genre).
            .knocksAtServer(while: page.silent) { again(); return true }
    }

    private func again() {
        guard page.silent, Date.now.timeIntervalSince(asked) > 5 else { return }   // token-lint: allow pause between own tries
        asked = .now
        retry()
    }
}

/// **A server that comes back tells nobody**, so a page that waits for one finds out by itself, at the Player's pace
/// (`asksWhenServerSilent`: 3, 6, 12, 24, then every 30 s). One small call (`checkConnection`), not the page's own: a page
/// without content would swap its message for placeholders on every try. The first answer is the server's return for the whole
/// app (`URLSessionHttpClient.returned`).
private struct KnocksAtServer: ViewModifier {
    let silent: Bool
    let answered: @MainActor () -> Bool
    @Environment(\.sectionActive) private var sectionActive
    @Environment(\.scenePhase) private var phase
    /// The page is not covered by another one in the stack.
    @State private var visible = true

    private var waits: Bool { silent && sectionActive && visible && phase == .active && AppCore.shared.session.online }

    func body(content: Content) -> some View {
        content
            .onAppear { visible = true }
            .onDisappear { visible = false }
            .task(id: waits) {
                guard waits else { return }
                var tries = 0
                while true {
                    try? await Task.sleep(for: .seconds(Self.pause(after: tries)))
                    guard !Task.isCancelled else { return }
                    tries += 1
                    guard case .ok = await AppCore.shared.session.checkConnection(), !Task.isCancelled else { continue }
                    if !answered() { return }
                }
            }
    }

    static func pause(after tries: Int) -> Double { min(3 * pow(2, Double(min(tries, 4))), 30) }
}

/// **Whether a page's outage is really over.** The sentence also goes while a list that never loaded shows its placeholders or its
/// error (a new capsule of the library): the server is back once the page stands on content without it.
struct OutageMemory {
    struct Page: Equatable { let silent: Bool; let loaded: Bool }
    private var away = false

    mutating func returned(_ page: Page, online: Bool) -> Bool {
        if page.silent { away = true; return false }
        guard away, page.loaded else { return false }
        away = false
        // Without a network the core takes the sentence back as well (the page then shows what is on the device): no return.
        return online
    }
}
