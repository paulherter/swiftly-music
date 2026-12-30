import SwiftUI
import SwiftlyDesign

/// **The page shows what was stored; its last refresh did not reach the server** (Start, Bibliothek, artist, genre). The card says so above
/// the content, in the core's words, with the way to try again; closed, it stays away until the next outage. The core clears
/// the sentence as soon as the server answers.
struct OutageNotice: View {
    let text: String?
    /// Room above the card, where the page's own pieces end right before it. Only while the card stands.
    var top: CGFloat = 0
    let retry: () -> Void
    @State private var closed = false
    /// "Erneut versuchen" runs. Without a sign of it a tap at a dead server looked as if nobody had heard it.
    @State private var trying = false
    @Environment(\.horizontalSizeClass) private var sizeClass

    var body: some View {
        VStack(spacing: 0) {
            if let text, !closed {
                SwiftlyNotice(card: String(localized: "Server ist abgetaucht"), caption: "\(text)",
                              hasPicture: false, picture: { EmptyView() },
                              actionTitle: "Erneut versuchen", actionLoading: trying, action: again,
                              closeGlyph: Image(icon: "xmark", size: 12), closeLabel: "Schließen") { closed = true }   // token-lint: allow close glyph, as the Player's notice
                    .musicParts()
                    // As high as its words: a page that hands out its height (artist) would stretch it over its neighbours.
                    .fixedSize(horizontal: false, vertical: true)
                    .padding(.top, top)
                    .padding(.horizontal, Theme.margin(wide: Theme.isWide(sizeClass)))
                    .padding(.bottom, SwiftlyTokens.Spacing.lg)
                    .transition(Motion.notice)
            }
        }
        .animation(Motion.noticeEase, value: text != nil && !closed)
        .onChange(of: text == nil) { _, answered in if answered { closed = false } }
    }

    private func again() {
        SwiftlyHaptics.tap(.light)
        trying = true
        retry()
        Task {
            // Long enough to be seen when the server refuses at once.
            async let seen: Void? = try? Task.sleep(for: .milliseconds(700))   // token-lint: allow shortest time of the spinner
            _ = await AppCore.shared.session.checkConnection()
            _ = await seen
            trying = false
        }
    }
}
