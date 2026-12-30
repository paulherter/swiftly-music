import SwiftUI
import SwiftlyDesign
import SwiftlyMusicCore

/// Measures of the sign-in on Apple TV (`Music-Gross-2026-12/tveinst.py`, 1920 x 1080).
enum MusicTVSignInSpec {
    /// Where the slot above the title begins; the title stands 20 under it.
    static let top: CGFloat = 190                  // token-lint: allow drawn: slot 190 to 340, title at 360
    static let topPeople: CGFloat = 110            // token-lint: allow drawn: title at 280
    static let topExpired: CGFloat = 150           // token-lint: allow drawn: title at 324 with its second line
    static let topCode: CGFloat = 200              // token-lint: allow drawn: the code's page has no mark
    static let slot: CGFloat = 150                 // token-lint: allow drawn round picture
    /// The first page: the app icon stands higher in its slot, and its rows wider apart.
    static let servicesIconLift: CGFloat = 9       // token-lint: allow drawn: icon to 331
    static let servicesTitle: CGFloat = 22         // token-lint: allow drawn: title at 362
    static let servicesTiles: CGFloat = 58         // token-lint: allow drawn: tiles at 482
    static let servicesButton: CGFloat = 59        // token-lint: allow drawn: "Adresse eingeben" at 740
    static let icon: CGFloat = 112                 // token-lint: allow drawn app icon
    static let column: CGFloat = TVSpec.formWidth
    static let tile = CGSize(width: 400, height: 200)   // token-lint: allow drawn service tile
    static let markInTile: CGFloat = 2.2           // token-lint: allow the Player's marks on Apple TV against the phone's
    static let markOnPage: CGFloat = 1.45          // token-lint: allow drawn mark, 52 high
    static let wide: CGFloat = SwiftlyTokens.TV.Spacing.xl
    static let peopleFit = 6                       // the drawn row; more scroll
    static let expiredCode = 0.35
}

/// The frame of a sign-in page: a slot for the mark or the face, the title, and one column under it.
struct MusicTVForm<Mark: View, Content: View>: View {
    let title: String
    var line: String?
    var top: CGFloat = MusicTVSignInSpec.top
    /// From the slot to the title.
    var gap: CGFloat = SwiftlyTokens.Spacing.blockGap
    @ViewBuilder let mark: Mark
    @ViewBuilder let content: Content

    var body: some View {
        // Open headers are longer than the screen.
        ScrollView {
            VStack(spacing: 0) {
                Color.clear.frame(height: MusicTVSignInSpec.slot).overlay(alignment: .bottom) { mark }
                MusicTVSignInTitle(title: title, line: line).padding(.top, gap)
                VStack(spacing: 0) { content }
                    .frame(minWidth: MusicTVSignInSpec.column)
            }
            .padding(.top, top)
            .padding(.bottom, Theme.edgeTop)
            .frame(maxWidth: .infinity)
        }
        .scrollClipDisabled()
        .ignoresSafeArea()
    }
}

/// The title of a page and its second line, in the sizes of a television (the package's are a phone's).
struct MusicTVSignInTitle: View {
    let title: String
    var line: String?

    var body: some View {
        VStack(spacing: SwiftlyTokens.TV.Spacing.sm) {
            Text(verbatim: title).font(MusicTVType.pageTitle).foregroundStyle(Theme.font).accessibilityAddTraits(.isHeader)
            if let line, !line.isEmpty { Text(verbatim: line).font(MusicTVType.meta).foregroundStyle(Theme.fontQuiet) }
        }
        .multilineTextAlignment(.center)
        .frame(maxWidth: TVSpec.messageWidth)
    }
}

/// A button as wide as the fields. While something is asked its ring stands beside the word, so the focus stays on it.
struct MusicTVFormButton: View {
    let title: Text
    var busy = false
    var width: CGFloat = MusicTVSignInSpec.column
    let action: () -> Void

    var body: some View {
        Button { if !busy { action() } } label: {
            HStack(spacing: SwiftlyTokens.TV.Spacing.sm) {
                if busy { ProgressView().accessibilityHidden(true) }
                title
            }
            .frame(width: width - 2 * SwiftlyTokens.TV.Spacing.lg)
        }
        .buttonStyle(.tv())
    }
}

/// The error under a field; without one it takes no room.
struct MusicTVSignInError: View {
    let text: String?
    var body: some View {
        if let text {
            Text(verbatim: text)
                .font(Theme.small)
                .foregroundStyle(Theme.error)
                .multilineTextAlignment(.center)
                .frame(maxWidth: TVSpec.messageWidth)
                .fixedSize(horizontal: false, vertical: true)
                .padding(.top, SwiftlyTokens.TV.Spacing.sm)
        }
    }
}

/// A service on the first page: the brand's mark on a flat tile that lights up under the focus.
struct MusicTVServiceTile: ButtonStyle {  // lint-components: allow tv focus style, package tv mode pending
    func makeBody(configuration: Configuration) -> some View { Inner(configuration: configuration) }

    private struct Inner: View {
        let configuration: ButtonStyleConfiguration
        @Environment(\.isFocused) private var focus

        var body: some View {
            let shape = RoundedRectangle(cornerRadius: SwiftlyTVLook.row, style: .continuous)
            configuration.label
                .background(focus ? Theme.raised : Theme.area, in: shape)
                .scaleEffect(configuration.isPressed ? SwiftlyTokens.State.pressedScale : (focus ? Theme.focusMagnifier : 1))
                .animation(Theme.focusAnimation, value: focus)
        }
    }
}

/// People side by side; the line scrolls once it is wider than the screen.
struct MusicTVPeople: View {
    let people: [SwiftlySwitcherPerson]
    var other: (() -> Void)?
    let pick: (String) -> Void

    var body: some View {
        let line = SwiftlySwitcher(.screen, people: people,
                                   other: other.map { (title: "Andere Person", glyph: Image(icon: "plus", size: 48), action: $0) },   // token-lint: allow drawn plus
                                   accent: Theme.accent, line: Theme.line, oneLine: true, pick: pick)
            .appParts()
        Group {
            if people.count + (other == nil ? 0 : 1) <= MusicTVSignInSpec.peopleFit {
                line
            } else {
                ScrollView(.horizontal) { line.padding(.horizontal, Theme.edgePage) }
                    .scrollIndicators(.hidden)
                    .scrollClipDisabled()
                    .frame(width: Theme.screenWidth)
            }
        }
        .focusSection()
    }
}

/// **Quick Connect**: the code, how long it still counts; after it ran out it fades and a new one can be fetched.
struct MusicTVSignInCode: View {
    let quick: QuickConnectView
    let again: () -> Void
    let back: () -> Void
    /// The code that ran out stays, dimmed; the core no longer hands it over.
    @State private var last: String?

    var body: some View {
        VStack(spacing: 0) {
            MusicTVSignInTitle(title: quick.title, line: quick.error ?? quick.hint)
                .frame(maxWidth: TVSpec.messageWidth)
            if quick.error == nil || last != nil {
                SwiftlyCode(Array(quick.code ?? last ?? ""), slots: 6, look: .app)
                    .opacity(quick.error == nil ? 1 : MusicTVSignInSpec.expiredCode)
                    .animation(Theme.reveal, value: quick.error == nil)
                    .padding(.top, MusicTVSignInSpec.wide)
            }
            if let wait = quick.waitLine {
                Text(verbatim: wait).font(Theme.small).monospacedDigit().foregroundStyle(Theme.fontQuiet)
                    .padding(.top, SwiftlyTokens.TV.Spacing.lg)
            }
            HStack(spacing: SwiftlyTokens.TV.Spacing.md) {
                if let label = quick.newCodeLabel { Button(action: again) { Text(verbatim: label) } }
                Button(action: back) { Text(verbatim: quick.passwordLabel) }
            }
            .buttonStyle(.tv())
            .padding(.top, MusicTVSignInSpec.wide)
            .focusSection()
        }
        .padding(.top, MusicTVSignInSpec.topCode)
        .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .top)
        .ignoresSafeArea()
        // The two buttons change places in the row when the code runs out; the focus follows to the new first one.
        .tvFocusGuard("music-code", key: quick.newCodeLabel != nil)
        .onChange(of: quick.code, initial: true) { _, code in if let code { last = code } }
    }
}
