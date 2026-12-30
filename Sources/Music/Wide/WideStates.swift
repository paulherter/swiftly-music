import SwiftlyDesign
import SwiftlyMusicCore
import SwiftUI

// MARK: Loading

extension EnvironmentValues {
    /// The quiet shapes of a loading page may show. For the first moment they keep their room unseen.
    @Entry var wideShapesShown = true
}

/// **When something loads.** For the first 300 ms nothing shows (a quick answer must not flash), then the quiet shapes for at
/// least half a second. `content` hears whether the shapes stand in for it; every `wideShapes()` inside follows the same clock.
struct WideHold<Content: View>: View {
    let waits: Bool
    @ViewBuilder let content: (_ loads: Bool) -> Content
    /// When the shapes came up; `nil`: they do not stand.
    @State private var since: ContinuousClock.Instant?

    private static var delay: Duration { .milliseconds(300) }   // token-lint: allow template: loading
    private static var least: Duration { .milliseconds(500) }   // token-lint: allow template: loading

    var body: some View {
        content(waits || since != nil)
            .environment(\.wideShapesShown, since != nil)
            .environment(\.sleeveShapes, SleeveShapes(shares: true, hidden: since == nil))
            .task(id: waits) {
                if waits {
                    guard since == nil else { return }
                    try? await Task.sleep(for: Self.delay)
                    if !Task.isCancelled { since = .now }
                } else if let since {
                    let left = Self.least - (ContinuousClock.now - since)
                    if left > .zero { try? await Task.sleep(for: left) }
                    if !Task.isCancelled { self.since = nil }
                }
            }
            .animation(Theme.reveal, value: waits || since != nil)
    }
}

/// `WideHold` for a list of its own: the shapes and the content fade over each other in one place.
struct WideWait<Content: View, Shapes: View>: View {
    let waits: Bool
    @ViewBuilder let content: () -> Content
    @ViewBuilder let shapes: () -> Shapes

    var body: some View {
        WideHold(waits: waits) { loads in
            ZStack(alignment: .top) {
                if loads { shapes().wideShapes().transition(.opacity) } else { content().transition(.opacity) }
            }
        }
    }
}

private struct WideShapes: ViewModifier {
    @Environment(\.wideShapesShown) private var shown

    func body(content: Content) -> some View {
        content
            .opacity(shown ? 1 : 0)
            .accessibilityHidden(!shown)
            .animation(Theme.reveal, value: shown)
    }
}

extension View {
    /// Quiet shapes: they come up with the page's clock (`WideHold`).
    func wideShapes() -> some View { modifier(WideShapes()) }
}

/// The songs of an album while they load, every shape where its song will stand.
struct WideTrackShapes: View {
    private static let widths: [CGFloat] = [150, 210, 120, 180]   // token-lint: allow template: album loads
    private static let rows = 16                                  // token-lint: allow a screen of songs

    var body: some View {
        VStack(spacing: 0) {
            ForEach(0 ..< Self.rows, id: \.self) { row in
                HStack(spacing: 0) {
                    SwiftlySkeleton(corner: SwiftlyCorner.coverMini, fill: Theme.area)
                        .frame(width: 16, height: 16)                    // token-lint: allow template: album loads
                        .frame(width: 60)                                // token-lint: allow template: title at 60
                    SwiftlySkeletonBar(width: Self.widths[row % Self.widths.count], height: 16, fill: Theme.area)   // token-lint: allow template: album loads
                    Spacer(minLength: 0)
                    WideTimeShape()
                }
                .frame(height: PageMetric.trackRow)
            }
        }
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(Text("Lädt"))
    }
}

/// Where a song's time and its "…" will stand.
struct WideTimeShape: View {
    var body: some View {
        SwiftlySkeletonBar(width: 28, height: 12, fill: Theme.area)   // token-lint: allow template: album loads
            .padding(.trailing, SwiftlyTokens.Size.controlHeight + SwiftlyTokens.Spacing.sm)
    }
}

/// Title and line under a tile that loads.
struct WideTileShapes: View {
    let side: CGFloat
    var round = false

    var body: some View {
        VStack(alignment: round ? .center : .leading, spacing: 0) {
            SwiftlySkeleton(corner: round ? side / 2 : SwiftlyTileMetrics.radius(.square, .phone, width: side), fill: Theme.area)
                .frame(width: side, height: side)
            SwiftlySkeletonBar(width: min(side, 120), height: 12, fill: Theme.area)   // token-lint: allow template: a rail loads
                .padding(.top, 10)                                                    // token-lint: allow template: a rail loads
            SwiftlySkeletonBar(width: 80, height: 12, fill: Theme.area)               // token-lint: allow template: a rail loads
                .padding(.top, 6)                                                     // token-lint: allow template: a rail loads
                .opacity(round ? 0 : 1)
        }
        .frame(width: side, height: side + WideMetric.captions, alignment: .top)
    }
}

// MARK: Nothing there

/// **A page or a list that has nothing to show**: a glyph, one line, its buttons beside each other. A second line only where it
/// names what is wrong.
struct WideStatus: View {
    let symbol: String
    let title: String
    var line: String?
    var primary: SwiftlyStatusAction?
    var second: SwiftlyStatusAction?
    /// Where its disc stands, as a share of the window's height.
    var share = Self.page

    static let page: CGFloat = 0.36   // token-lint: allow template: disc at 38 %, less the status part's own room
    static let list: CGFloat = 0.28   // token-lint: allow template: disc at 30 %, less the status part's own room

    var body: some View {
        // `.offline` also for a failure: the quiet glyph, and the page keeps its own ground.
        SwiftlyStatusPage(primary == nil ? .empty : .offline, placement: .page, symbol: Image(icon: symbol, size: 28),   // token-lint: allow status glyph, as PageMessage
                          title: Text(verbatim: title), text: line.map { Text(verbatim: $0) },
                          primary: primary, secondary: second, look: MusicPartsA.statusLook)
            .environment(\.swiftlyStatusButtonsBeside, true)
            .modifier(StatusPlace(share: share))
    }
}

/// **A page that could not be read.** The music on the device is the second way on, where there is some. An expired sign-in says
/// so and leads to it: trying again cannot help there.
struct WideFailed: View {
    let title: String
    var line: String?
    var symbol = "wifi.slash"
    let retry: String
    let action: () -> Void
    private let session = AppCore.shared.session
    @Environment(\.musicPush) private var push

    var body: some View {
        if session.signInExpired {
            WideExpired()
        } else {
            WideStatus(symbol: symbol, title: title, line: line, primary: SwiftlyStatusAction(Text(verbatim: retry), perform: action),
                       second: WideDownload.way(push))
        }
    }
}

/// The sign-in has run out and nothing is stored to show.
struct WideExpired: View {
    @Environment(\.musicSignInAgain) private var signInAgain
    @Environment(\.musicPush) private var push

    var body: some View {
        WideStatus(symbol: "person", title: String(localized: "Die Anmeldung ist abgelaufen"),
                   primary: SwiftlyStatusAction(Text("Neu anmelden"), perform: { signInAgain() }), second: WideDownload.way(push))
    }
}

/// **The server did not answer, but what was stored is still there**: one row over the content, with the way to try again. The
/// core takes its sentence back once the server answers, then the row goes.
struct WideOutage: View {
    let text: String?
    /// The row reaches from margin to margin; a list beside a cover has no margins of its own.
    var margin = WideMetric.pageMargin
    let retry: () -> Void
    /// "Erneut versuchen" runs. Without a sign of it a click at a dead server looked as if nobody had heard it.
    @State private var trying = false

    var body: some View {
        VStack(spacing: 0) {
            if let text {
                HStack(spacing: SwiftlyTokens.Spacing.md) {
                    Image(icon: "wifi.slash", size: WideMetric.toolGlyph)
                        .font(.app(size: WideMetric.toolGlyph))
                        .foregroundStyle(Theme.fontQuiet)
                        .accessibilityHidden(true)
                    Text(verbatim: Self.first(text)).growing(Theme.bodyStep).foregroundStyle(Theme.font).lineLimit(1)
                    Spacer(minLength: 0)
                    Button(action: again) {
                        Text("Erneut versuchen")
                            .growing(Theme.listTitleStep)
                            .foregroundStyle(Theme.accent)
                            .lineLimit(1)
                            .fixedSize()
                            .opacity(trying ? 0 : 1)
                            .overlay { if trying { SwiftlySpinner(diameter: SwiftlyPartsTheme.spinnerSmall) } }
                            .frame(maxHeight: .infinity)
                            .contentShape(Rectangle())
                    }
                    .buttonStyle(SwiftlyWashPressStyle(.dim))
                    .disabled(trying)
                }
                .padding(.horizontal, SwiftlyTokens.Spacing.lg)
                .frame(minHeight: WideMetric.outage)
                .fixedSize(horizontal: false, vertical: true)
                .background(Theme.area, in: RoundedRectangle(cornerRadius: SwiftlyCorner.menuRow, style: .continuous))
                .padding(.horizontal, margin)
                .padding(.bottom, SwiftlyTokens.Spacing.xl)
                .transition(Motion.notice)
            }
        }
        .animation(Motion.noticeEase, value: text == nil)
        .spokenNotice(text)
    }

    private func again() {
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

    /// The row has one line: what is wrong, without the core's question after it.
    private static func first(_ text: String) -> String {
        text.range(of: ". ").map { String(text[..<$0.lowerBound]) + "." } ?? text
    }
}

// MARK: Downloads

/// What the download button of a page does: it loads, a tap on the running ring stops at once, and what is on the device only
/// leaves after a question.
@MainActor
enum WideDownload {
    /// The way to the music on this device, where there is some.
    static func way(_ push: @escaping @MainActor (MusicRoute) -> Void) -> SwiftlyStatusAction? {
        let smart = AppCore.shared.session.smartDownloads.view
        guard smart.autoBytes + smart.manualBytes > 0 else { return nil }
        return SwiftlyStatusAction(Text("Geladene Musik")) { push(.downloaded) }
    }

    static func tapped(_ state: DownloadState, load: () -> Void, remove: @escaping @MainActor () -> Void) {
        switch state {
        case .notLoaded, .failed: load()
        case .waiting, .loading:
            SwiftlyHaptics.tap(.light)
            remove()
        case .loaded: ask(remove)
        }
    }

    static func ask(_ remove: @escaping @MainActor () -> Void) {
        AppCore.shared.session.playlistEditModel().confirm(title: String(localized: "Download entfernen?"), message: "",
                                                           actionLabel: String(localized: "Entfernen")) { remove() }
    }
}
