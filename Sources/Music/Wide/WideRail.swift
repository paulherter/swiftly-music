import SwiftlyDesign
import SwiftlyMusicCore
import SwiftUI

/// **A rail of the wide layout**: the shared heading and a row of tiles, 172 wide at every window width.
struct WideRail<Tiles: View>: View {
    let title: String
    var all: (() -> Void)?
    var margin = WideMetric.pageMargin
    var gap = StartMetric.gapBetweenRails
    @ViewBuilder let tiles: () -> Tiles

    var body: some View {
        VStack(alignment: .leading, spacing: StartMetric.titleToTiles) {
            MusicRailHeader(title: title, all: all)
                .frame(minHeight: SwiftlyRailTheme.linkRowHeight)
                .padding(.horizontal, margin)
            ScrollView(.horizontal, showsIndicators: false) {
                LazyHStack(alignment: .top, spacing: Theme.tileSpacing) { tiles() }
                    .padding(.horizontal, margin)
            }
            .swiftlyRailHoverRoom()   // on the iPad the grown tile keeps its edges, the round ones too
            .modifier(WideRailEnd())
        }
        .padding(.bottom, gap)
    }
}

/// A rail runs out before the column instead of being cut there.
private struct WideRailEnd: ViewModifier {
    private static let run = SwiftlyTokens.Spacing.xl

    func body(content: Content) -> some View {
        content.mask {
            HStack(spacing: 0) {
                Color.black   // token-lint: allow soft edge mask
                LinearGradient(colors: [.black, .clear], startPoint: .leading, endPoint: .trailing).frame(width: Self.run)   // token-lint: allow soft edge mask
            }
            .padding(.vertical, -Self.run)
        }
    }
}

/// **The play mark on the tile under the pointer** (Mac): the cover a little darker, a white disc in its corner. A tile without
/// something to play (an artist, a genre, an album outside the library) has none.
struct WidePlayable: ViewModifier {
    let route: MusicRoute?
    let side: CGFloat
    /// The artist the tile's second line names.
    var artist: String?
    @State private var hovers = false
    @Environment(\.musicPush) private var push

    private static let shade = 0.28            // token-lint: allow template: cover under the pointer
    private static let glyph: CGFloat = 18     // token-lint: allow template: play mark

    func body(content: Content) -> some View {
        if WideMetric.desktop, let route, WidePlay.plays(route) {
            content
                // The pointer on the play mark or on a name is still on the tile.
                .environment(\.swiftlyHoverHeld, hovers)
                .overlay {
                    ZStack(alignment: .topLeading) {
                        if hovers { mark(route).transition(.opacity) }
                    }
                    .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
                    .animation(SwiftlyMotion.animation(.select, reduceMotion: Theme.motionReduced), value: hovers)
                }
                .modifier(WideLinks(on: hovers, ways: artist.map { id in [.line: { _ in push(.artist(id: id)) }] } ?? [:]))
                .modifier(WideHover(on: $hovers))
                .accessibilityAction(named: Text("Abspielen")) { WidePlay.start(route, push: push) }
        } else {
            content
        }
    }

    private func mark(_ route: MusicRoute) -> some View {
        SwiftlyTokens.Colors.surfaceBase.color.opacity(Self.shade)
            .clipShape(RoundedRectangle(cornerRadius: SwiftlyTileMetrics.radius(.square, .phone, width: side), style: .continuous))
            .allowsHitTesting(false)
            .overlay(alignment: .bottomTrailing) {
                Button { WidePlay.start(route, push: push) } label: {
                    Image(icon: "play.fill", size: Self.glyph)
                        .font(.app(size: Self.glyph))
                        .foregroundStyle(SwiftlyTokens.Colors.surfaceBase.color)
                        .frame(width: WideMetric.playMark, height: WideMetric.playMark)
                        .background(SwiftlyTokens.Colors.baseWhite.color, in: Circle())
                        .contentShape(Circle())
                }
                .buttonStyle(Theme.PressButton())
                .padding(WideMetric.playInset)
            }
            .frame(width: side, height: side)
            .accessibilityHidden(true)   // the tile has an action of its own for it
    }
}

/// Starts what a tile stands for without its page: the page's model loads and takes the one intent, as the long-press menu does.
@MainActor
enum WidePlay {
    static func plays(_ route: MusicRoute) -> Bool {
        switch route {
        case .album, .playlist, .favourites, .mix: true
        default: false
        }
    }

    static func start(_ route: MusicRoute, push: @escaping @MainActor (MusicRoute) -> Void) {
        let session = AppCore.shared.session
        guard session.player != nil else { return }
        switch route {
        case .album(let id): AlbumOpen.playNow(id: id, push: push)
        case .playlist(let id): list(route) { session.playlistModel(playlistId: id) }
        case .favourites: list(route) { session.playlistModel(playlistId: nil) }
        case .mix(let target): list(route) { session.mixModel(target: target) }
        default: break
        }
    }

    private static func list(_ route: MusicRoute, model make: @escaping @MainActor () -> TrackListModel) {
        AlbumOpen.playWish("play \(route)") {   // the newer choice wins over one that still loads
            let model = make()
            let watch = Task { await model.observe() }
            defer { watch.cancel() }
            // Another song starting meanwhile means the user chose something else.
            let playing = AppCore.shared.session.player?.now.trackId
            await model.start()
            let deadline = ContinuousClock.now + .seconds(25)   // token-lint: allow load timeout, as the long-press menu
            while ContinuousClock.now < deadline, !Task.isCancelled {
                guard AppCore.shared.session.player?.now.trackId == playing else { return nil }
                switch model.view.screen {
                case .loaded:
                    model.playAll()
                    AppCore.shared.session.recentChanged()
                    return nil
                case .empty(_, let title): return title
                case .error(let message, _): return message
                case .loading: try? await Task.sleep(for: .milliseconds(40))   // token-lint: allow load poll
                }
            }
            return Task.isCancelled ? nil : String(localized: "Playlist nicht geladen")
        }
    }
}

/// The run-out under the search field, only once the page has scrolled. The scroll writes one flag, never the page.
/// On the Mac the shell draws it (`WideTopDark`): the page ends before the column, and its own fade stopped there in a hard edge.
struct WideTopFade: ViewModifier {
    @State private var scrolled = false
    @Environment(\.wideGrounds) private var grounds
    @Environment(\.wideGroundKey) private var key
    private var shared: Bool { grounds != nil && key != nil }

    func body(content: Content) -> some View {
        content
            .swiftlyTopEdgeIsOurs()   // the Mac lays a lighter strip over the page under its title bar
            .onScrollGeometryChange(for: Bool.self) { $0.contentOffset.y + $0.contentInsets.top > 4 } action: { _, new in   // token-lint: allow a page at rest
                scrolled = new
                if shared, let key { grounds?.fade(new, for: key) }
            }
            .modifier(WideScrollCalm())
            .overlay(alignment: .top) {
                if !shared { WideTopDark(on: scrolled) }
            }
    }
}

/// The dark strip under the search row.
struct WideTopDark: View {
    let on: Bool

    var body: some View {
        WideFade(edge: .top)
            .opacity(on ? 1 : 0)
            .animation(SwiftlyMotion.animation(.select, reduceMotion: Theme.motionReduced), value: on)
            .ignoresSafeArea(edges: .top)
    }
}

/// The Mac's, over page and column at once. A body of its own: only this strip is drawn again when a page leaves its top.
struct WideTopDarkHost: View {
    let grounds: WideGrounds
    var body: some View { WideTopDark(on: grounds.faded) }
}

/// On a scroll view: what costs the whole page a pass has to wait while it moves. Placeholders breathe on one clock that updates the
/// page on every beat, and the pointer over it is looked up anew at every step (`WidePointerGate`).
struct WideScrollCalm: ViewModifier {
    @State private var calm = WideCalm()

    func body(content: Content) -> some View {
        content
            .onScrollGeometryChange(for: CGFloat.self) { ($0.contentOffset.y / 8).rounded() } action: { _, _ in calm.moved() }   // token-lint: allow a step of a scroll
            .background(WideWindowOf { calm.window = $0 })
            .onDisappear { calm.rest() }
    }
}

/// Tells the window a page stands in.
private struct WideWindowOf: UIViewRepresentable {
    let told: @MainActor (UIWindow?) -> Void

    final class Probe: UIView {
        var told: (@MainActor (UIWindow?) -> Void)?
        override func didMoveToWindow() { super.didMoveToWindow(); told?(window) }
    }

    func makeUIView(context: Context) -> Probe {
        let view = Probe()
        view.isUserInteractionEnabled = false
        view.told = told
        return view
    }
    func updateUIView(_ view: Probe, context: Context) {}
}

/// Holds the placeholders' breathing and the pointer from the first step of a scroll until the page has stood still for a moment, whatever moves
/// it: wheel, trackpad, keys or the way back to the top. A page that goes away in the middle lets go of it.
@MainActor
private final class WideCalm {
    weak var window: UIWindow?
    /// The window that is held: the page may have left it by the time it lets go.
    private weak var held: UIWindow?
    private var holds = false, gated = false
    private var last = ContinuousClock.now
    private var wait: Task<Void, Never>?
    private static let still: Duration = .milliseconds(250)   // token-lint: allow a page at rest
    /// Longer than this for one step: the page only rolls out, and what comes to rest under the pointer may answer again.
    private static let slow: Duration = .milliseconds(50)     // token-lint: allow under 160 points a second

    func moved() {
        let quick = ContinuousClock.now - last < Self.slow
        last = .now
        if quick { gate(true) }
        guard !holds else { return }
        holds = true
        SwiftlyLoops.hold(true)
        wait = Task { [weak self] in
            while let self, holds {
                let since = ContinuousClock.now - last
                if since >= Self.still { return rest() }
                if since >= Self.slow { gate(false) }
                try? await Task.sleep(for: (since < Self.slow ? Self.slow : Self.still) - since)
                if Task.isCancelled { return }
            }
        }
    }

    private func gate(_ on: Bool) {
        guard on != gated else { return }
        gated = on
        if on { held = window }
        WidePointerGate.hold(on, in: held)
    }

    func rest() {
        gate(false)
        guard holds else { return }
        holds = false
        wait?.cancel()
        SwiftlyLoops.hold(false)
    }

    isolated deinit { rest() }
}
