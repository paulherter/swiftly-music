import SwiftlyDesign
import SwiftlyMusicCore
import SwiftUI

/// **Where everything stands in the iPad's big player** (template: 1376 x 1032 and 1032 x 1376). On its side: the cover on the
/// left, the open pane on the right, both shrinking together on a smaller iPad; without a pane the cover stands in the middle.
/// Upright: a large cover, and with a pane a small one over it beside the name, as on the phone.
struct WideBigLayout: Equatable {
    let size: CGSize
    let split: Bool

    static let top: CGFloat = 40            // token-lint: allow template: top row
    static let edge: CGFloat = 20           // token-lint: allow template: discs and times from the edge
    static let lineSide: CGFloat = 96       // token-lint: allow template: time line from the edge
    static let lineBottom: CGFloat = 112    // token-lint: allow template: time line from the bottom
    static let rowBottom: CGFloat = 52      // token-lint: allow template: buttons from the bottom
    static let gap: CGFloat = 80            // token-lint: allow template: cover to pane
    static let paneMost: CGFloat = 584      // token-lint: allow template: pane
    static let titleTop: CGFloat = 32       // token-lint: allow template: cover to title
    static let discStep: CGFloat = 8        // token-lint: allow template: discs 48 apart

    private static let coverMost: CGFloat = 520      // token-lint: allow template: cover
    private static let uprightCover: CGFloat = 800   // token-lint: allow template: cover of the upright iPad, 1032 wide
    private static let uprightPage: CGFloat = 1032   // token-lint: allow template: the page the 800 are meant for
    private static let smallCover: CGFloat = 96      // token-lint: allow template: cover over a pane
    private static let smallTop: CGFloat = 124       // token-lint: allow template: cover over a pane
    private static let smallColumn: CGFloat = 760    // token-lint: allow template: lyrics and queue upright
    private static let smallWords: CGFloat = 116     // token-lint: allow template: name beside the small cover
    private static let paneTop: CGFloat = 128        // token-lint: allow template: small cover to the pane

    private var upright: Bool { size.height > size.width }
    /// The small cover with the name beside it.
    private var small: Bool { upright && split }

    // What the name is set in.
    var title: CGFloat { small ? 24 : upright ? 34 : 30 }     // token-lint: allow template: title
    var artist: CGFloat { small ? 18 : upright ? 22 : 20 }    // token-lint: allow template: artist
    var heart: CGFloat { upright && !small ? 28 : 26 }        // token-lint: allow template: heart beside the name
    var corner: CGFloat { small ? 14 : upright ? 30 : SwiftlyCorner.card }   // token-lint: allow template: cover's corner
    /// A line of the lyrics, smaller where the whole player is.
    var lyrics: CGFloat { max(40 * (upright ? min(1, size.width / Self.uprightPage) : share), 26).rounded() }   // token-lint: allow template: lyrics of the big player, at least the column's
    /// Title and artist.
    private var words: CGFloat { upright ? 76 : 68 }          // token-lint: allow template: 42 + 4 + 30, 38 + 4 + 26

    private var room: (top: CGFloat, height: CGFloat) {
        let top = Self.top + SwiftlyTokens.Size.playerGlass + SwiftlyTokens.Spacing.lg
        return (top, max(size.height - Self.lineBottom - SwiftlyTokens.Spacing.xl - top, 0))
    }
    /// Cover, gap and pane together are as wide as the time line, at most their template size.
    private var share: CGFloat { min(1, max(size.width - 2 * Self.lineSide, 0) / (Self.coverMost + Self.gap + Self.paneMost)) }
    private var column: CGFloat { min(Self.smallColumn, max(size.width - 2 * Self.lineSide, 0)) }

    var cover: CGRect {
        if small { return CGRect(x: (size.width - column) / 2, y: Self.smallTop, width: Self.smallCover, height: Self.smallCover) }
        let wide = upright ? Self.uprightCover * min(1, size.width / Self.uprightPage)
            : split ? Self.coverMost * share : min(Self.coverMost, size.width - 2 * Self.lineSide)
        let under = Self.titleTop + words
        let side = max(min(wide, room.height - under), 0)
        let left = (size.width - side - (split ? (Self.gap + Self.paneMost) * share : 0)) / 2
        return CGRect(x: left, y: room.top + (room.height - side - under) / 2, width: side, height: side)
    }

    var name: CGRect {
        let cover = cover
        if small { return CGRect(x: cover.minX + Self.smallWords, y: cover.minY, width: max(column - Self.smallWords, 0), height: cover.height) }
        return CGRect(x: cover.minX, y: cover.maxY + Self.titleTop, width: cover.width, height: words)
    }

    /// The pane, its own side margins outside the template's column.
    var pane: CGRect {
        let side = QueueMetric.side, cover = cover
        if small {
            let top = cover.minY + Self.paneTop
            return CGRect(x: cover.minX - side, y: top, width: column + 2 * side, height: max(room.top + room.height - top, 0))
        }
        return CGRect(x: cover.maxX + Self.gap * share - side, y: cover.minY, width: Self.paneMost * share + 2 * side,
                      height: name.maxY - cover.minY)
    }
}

/// **The big player over the wide app** (iPad): it grows out of the floating player and goes back into it, on the package's cover
/// and the phone's `SheetState`. The Mac has none.
struct WidePlayerCover: ViewModifier {
    let sheet: SheetState
    let now: NowPlayingSource?
    let namespace: Namespace.ID
    /// The whole window, status bar included.
    let window: CGSize
    /// The playback keys: the root's own do not reach through a cover.
    let keys: AnyView
    @Environment(\.musicPush) private var push

    func body(content: Content) -> some View {
        if WideMetric.desktop {
            content
        } else {
            content
                .swiftlyPlayerCover(item: Binding(get: { sheet.cover }, set: { sheet.cover = $0 }), source: MusicPlayerCover.source, in: namespace,
                                    reduceMotion: Theme.motionReduced, fades: true,
                                    mayClose: { mayClose(at: $0) }, stands: { sheet.send(.stands($0)) }, onDismiss: { sheet.send(.gone) }) { _ in
                    WidePlayerStage(sheet: sheet, now: now)
                        .background { keys }
                        .environment(\.musicPush, push)
                        .dynamicTypeSize(...DynamicTypeSize.accessibility1)
                        .preferredColorScheme(.dark)
                        .swiftlyFullRateOnTouch()
                }
        }
    }

    private func mayClose(at finger: CGPoint) -> Bool {
        // A sheet over the player takes its own pull, and the time line holds the finger.
        if sheet.menu != nil || MusicMenuState.shared.request != nil || AppCore.shared.deviceSheet.isOpen || ActionSheetState.shared.opened
            || WideMenuState.shared.opened || WideNameState.shared.question != nil { return false }
        if now?.scrubbing == true { return false }
        guard sheet.pane == .queue else { return true }
        // A row's handle lifts the row.
        let pane = WideBigLayout(size: window, split: true).pane
        return !(finger.x > pane.maxX - QueueMetric.trail - QueueMetric.handle && finger.y > pane.minY && finger.y < pane.maxY)
    }
}

/// What stands in the cover. The last song stays while the cover leaves because the music is over.
private struct WidePlayerStage: View {
    let sheet: SheetState
    let now: NowPlayingSource?
    @State private var last: NowPlayingSource?

    var body: some View {
        ZStack {
            Theme.reason
            if let shown = now ?? last { WideBigPlayer(sheet: sheet, now: shown) }
        }
        .ignoresSafeArea()
        .onChange(of: now.map(ObjectIdentifier.init), initial: true) { if let now { last = now } }
    }
}

private struct WideBigPlayer: View {
    @Bindable var sheet: SheetState
    let now: NowPlayingSource
    @Environment(\.musicPush) private var push
    @State private var morePlace = WideMenuPlace()
    @State private var artistPlace = WideMenuPlace()

    private typealias L = WideBigLayout
    private static let skip: CGFloat = 30    // token-lint: allow template: previous, next
    private static let play: CGFloat = 46    // token-lint: allow template: play
    private static let step: CGFloat = 88    // token-lint: allow template: middle to middle of the transport
    private static let box: CGFloat = 64     // token-lint: allow touch area of the transport
    private static let glyph: CGFloat = 22   // token-lint: allow template: bare glyphs, as on the phone
    private static let outer: CGFloat = 76   // token-lint: allow template: previous to shuffle, next to repeat, middle to middle
    /// Shuffle and repeat stand beside the transport from this width on; under it they lead the menu.
    private static let extrasRoom: CGFloat = 600   // token-lint: allow narrow window

    private static let rest: CGFloat = 0.8   // token-lint: allow template: cover while the music rests

    private static func breath(_ spring: SwiftlySpring) -> Animation { .spring(duration: spring.duration, bounce: spring.bounce) }

    private var rests: Bool { !now.isPlaying && now.phase != .loading }

    private var pane: WidePane? {
        switch sheet.pane {
        case .player: nil
        case .lyrics: .lyrics
        case .queue: .queue
        }
    }

    var body: some View {
        GeometryReader { box in
            let layout = L(size: box.size, split: pane != nil)
            ZStack(alignment: .topLeading) {
                WideCoverGround(now: now)
                song(layout)
                if let pane {
                    WidePaneStack(now: now, pane: pane, height: layout.pane.height, lineSize: layout.lyrics)
                        .frame(width: layout.pane.width)
                        .offset(x: layout.pane.minX, y: layout.pane.minY)
                        .transition(.opacity)
                }
                top(extras: box.size.width < Self.extrasRoom).offset(y: L.top)
                foot(extras: box.size.width >= Self.extrasRoom).frame(maxHeight: .infinity, alignment: .bottom)
                WideProblem(now: now, bottom: L.lineBottom + SwiftlyTokens.Spacing.xl)
                if sheet.carriesMenus || sheet.menu != nil {
                    ZStack {
                        PlayerSheets(sheet: sheet, now: now, menu: $sheet.menu)
                        MusicSheets().environment(\.wide, true)
                    }
                    .musicMenuSheetLook()
                    .zIndex(1)
                }
                WideNotes(now: now, problems: false)
                    .padding(.bottom, L.lineBottom + SwiftlyTokens.Spacing.xl)
                    .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .bottom)
                WideMenuHost().musicMenuSheetLook().zIndex(2)
                WideNameHost().zIndex(2)
            }
            .animation(SwiftlyMotion.animation(.standard, reduceMotion: Theme.motionReduced), value: sheet.pane)
        }
        .dynamicTypeSize(...playerTextCap)
        .accessibilityElement(children: .contain)
        .accessibilityIdentifier("wide-big-player")
        .accessibilityAction(.escape) { sheet.send(.close) }
    }

    // MARK: Cover and name

    /// Cover and name each have a place of their own, so they glide there when a pane opens.
    @ViewBuilder private func song(_ layout: WideBigLayout) -> some View {
        let side = layout.cover.width
        SongFade(value: now.coverValue, opaque: { $0.image != nil }) { song in
            SheetCover(image: song.image, glyph: song.pending ? nil : min(PageMetric.glyph, side / 2))
                .frame(width: side, height: side)
        }
        .frame(width: side, height: side)
        .clipShape(RoundedRectangle(cornerRadius: layout.corner, style: .continuous))
        .softShadow(corner: layout.corner)
        // While the music rests the big cover steps back, as on the iPhone; the small one beside a pane stays.
        .scaleEffect(rests && pane == nil && !Theme.motionReduced ? Self.rest : 1)
        .animation(Self.breath(rests ? SwiftlyMotion.Stage.pause : SwiftlyMotion.Stage.play), value: rests)
        .offset(x: layout.cover.minX, y: layout.cover.minY)
        HStack(alignment: .center, spacing: SwiftlyTokens.Spacing.sm) {
            VStack(alignment: .leading, spacing: SwiftlyTokens.Spacing.xs) {
                way(now.title, size: layout.title, weight: .bold, ink: PlayerInk.white, route: now.albumId.map { .album(id: $0) })
                    .accessibilityAddTraits(.isHeader)
                artist(layout.artist)
            }
            .frame(maxWidth: .infinity, alignment: .leading)
            MusicPlusButton(id: now.id, on: now.isFavorite, glyph: layout.heart, side: SwiftlyTokens.Size.playerGlass, disc: true) { now.toggleFavorite() }
                .padding(.trailing, -(SwiftlyTokens.Size.playerGlass - layout.heart) / 2)   // the glyph ends with the cover
        }
        .frame(width: layout.name.width, height: layout.name.height)
        .offset(x: layout.name.minX, y: layout.name.minY)
    }

    @ViewBuilder private func artist(_ size: CGFloat) -> some View {
        let text = Text(verbatim: now.artist).growing(size).foregroundStyle(PlayerInk.quiet).lineLimit(1)
        if !ArtistPick.reachable(now.artists).isEmpty {
            Button { WideMenus.artists(now.artists, at: artistPlace.frame) { leave(.artist(id: $0)) } } label: { text.contentShape(Rectangle()) }
                .buttonStyle(Theme.PressButton())
                .wideMenuPlace(artistPlace)
        } else if let id = now.artistId {
            Button { leave(.artist(id: id)) } label: { text.contentShape(Rectangle()) }
                .buttonStyle(Theme.PressButton())
        } else { text }
    }

    @ViewBuilder private func way(_ words: String, size: CGFloat, weight: Font.Weight, ink: Color, route: MusicRoute?) -> some View {
        let text = Text(verbatim: words).growing(size, weight).foregroundStyle(ink).lineLimit(1)
        if let route {
            Button { leave(route) } label: { text.contentShape(Rectangle()) }.buttonStyle(Theme.PressButton())
        } else { text }
    }

    /// The page opens once the player is down.
    private func leave(_ route: MusicRoute) {
        let push = push
        sheet.send(.close)
        sheet.whenClosed { push(route) }
    }

    // MARK: Top and foot

    /// As on the phone: close on the left, the menu on the right, bare glyphs.
    private func top(extras: Bool) -> some View {
        HStack {
            WideBarButton(symbol: "chevron.down", label: Text("Schließen"), glyph: Self.glyph) { sheet.send(.close) }
            Spacer()
            WideBarButton(symbol: "ellipsis", label: Text("Mehr"), glyph: Self.glyph) {
                WideMenus.player(now, heart: false, extras: extras, at: morePlace.frame, edge: .trailing) { leave($0) }
            }
            .wideMenuPlace(morePlace)
        }
        .padding(.horizontal, L.edge)
        .frame(height: SwiftlyTokens.Size.playerGlass)
    }

    private func foot(extras: Bool) -> some View {
        let touch = SwiftlyTokens.Size.controlHeight
        return ZStack(alignment: .bottom) {
            WideSeek(now: now, live: true, slot: L.lineSide - L.edge - SwiftlyTokens.Spacing.md, gap: SwiftlyTokens.Spacing.md)
                .frame(height: touch)
                .padding(.bottom, L.lineBottom - touch / 2)
            ZStack {
                HStack(spacing: L.discStep) {
                    WideBarButton(symbol: "music.mic", label: Text("Songtext"), glyph: Self.glyph, on: pane == .lyrics) { sheet.send(.pane(.lyrics)) }
                    WideBarButton(symbol: "music.note.list", label: Text("Warteschlange"), glyph: Self.glyph, on: pane == .queue) { sheet.send(.pane(.queue)) }
                    Spacer()
                    WideDeviceButton(now: now, under: true)
                }
                WideTransport(now: now, skip: Self.skip, play: Self.play, box: Self.box, step: Self.step)
                if extras {
                    WideBarButton(symbol: "shuffle", label: Text("Zufall"), glyph: Self.glyph, on: now.shuffle) { now.toggleShuffle() }
                        .accessibilityValue(now.shuffle ? Text("An") : Text("Aus"))
                        .offset(x: -Self.step - Self.outer)
                    WideBarButton(symbol: now.repeatMode == .one ? "repeat.1" : "repeat", label: Text("Wiederholen"),
                                  glyph: Self.glyph, on: now.repeatMode != .off) { now.cycleRepeat() }
                        .accessibilityValue(now.repeatMode == .one ? Text("Eins") : now.repeatMode == .off ? Text("Aus") : Text("Alle"))
                        .offset(x: Self.step + Self.outer)
                }
            }
            .frame(height: Self.box)
            .padding(.bottom, L.rowBottom - Self.box / 2)
        }
        .padding(.horizontal, L.edge)
    }
}

/// The core's sentence about a song that does not play, over the time line.
private struct WideProblem: View {
    let now: NowPlayingSource
    let bottom: CGFloat

    var body: some View {
        ZStack(alignment: .bottom) {
            if let problem = now.problem {
                SwiftlyToast(text: problem, placement: .bottom, close: now.phase == .failed ? nil : { now.onProblemSeen() })
                    .transition(.opacity)
                    .accessibilityIdentifier("player-problem")
            }
        }
        .padding(.bottom, bottom)
        .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .bottom)
        .environment(\.swiftlyToastLook, MusicPartsA.toastLook)
        .animation(SwiftlyMotion.animation(.standard, reduceMotion: Theme.motionReduced), value: now.problem)
        .allowsHitTesting(false)
        .knocksAtServer(while: now.awaitsServer) { ServerReturn.shared.happened(); return false }
    }
}
