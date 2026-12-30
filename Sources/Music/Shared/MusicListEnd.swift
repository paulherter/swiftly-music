import SwiftUI
import SwiftlyDesign
import SwiftlyMusicCore

/// **The end of every paged list** (Bibliothek, the "Alle" lists of Start, a genre's albums) on iPhone, iPad and Mac.
/// The core decides the state (`ListEnd`): nothing, a spinner while a page is on its way, or, when a page failed,
/// one short line and "Erneut versuchen" (the package's inline status, like the lists' own empty and error states).
struct MusicListEnd: View {
    let end: ListEnd
    let retry: () -> Void
    /// Asks for the next page. The rows ask when they appear; a list that learns only afterwards that there is more (a
    /// remembered one, once the server answered) has its last rows on screen already, so its end asks too when it is seen.
    let more: () -> Void
    var look: SwiftlyStatusLook = .tokens

    var body: some View {
        switch end {
        case .complete:
            EmptyView()
        case .more:
            Color.clear
                .frame(height: 1)   // token-lint: allow a point to be seen by
                .onScrollVisibilityChange(threshold: 0.1) { if $0 { more() } }   // token-lint: allow any of it
                .accessibilityHidden(true)
        case .loading:
            ring
                .frame(maxWidth: .infinity)
                .padding(.vertical, SwiftlyTokens.Spacing.xl)
                // The package ring is silent; the element around it speaks.
                .accessibilityElement(children: .ignore)
                .accessibilityLabel(Text("Lädt"))
        case .failed(let message, let retryLabel):
            SwiftlyStatusPage(.error, placement: .inline, text: Text(verbatim: message),
                              primary: SwiftlyStatusAction(Text(verbatim: retryLabel), perform: retry),
                              look: look, top: SwiftlyTokens.Spacing.lg)
                .padding(.bottom, SwiftlyTokens.Spacing.xl)
        }
    }

    /// The app's own ring on touch; the Mac keeps the system's small one.
    private var ring: some View {
        #if os(macOS)
        ProgressView().controlSize(.small)
        #else
        SwiftlySpinner(color: look.textQuiet)
        #endif
    }
}

extension ListEnd {
    /// Reaching the end asks for the next page (not while one is on its way, not after one failed).
    var wantsMore: Bool {
        if case .more = self { return true }
        return false
    }
}
