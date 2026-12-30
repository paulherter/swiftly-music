import SwiftUI
import SwiftlyDesign
import SwiftlyMusicCore

// The small parts the Apple TV pages of Swiftly Music share. Buttons, tiles, rows, glass, sheets and the time bar are the
// design package's; here is only what Music puts into them.

// MARK: - Covers

/// The surface where a cover is missing: the raised grey with the bars, or a person for an artist.
struct MusicTVNoCover: View {
    let side: CGFloat
    var symbol = NoCover.music

    var body: some View {
        Theme.raised
            .overlay {
                Image(icon: symbol, size: (side * MusicTVSpec.noCoverGlyph).rounded())
                    .font(.app(size: (side * MusicTVSpec.noCoverGlyph).rounded()))
                    .foregroundStyle(Theme.fontQuiet)
            }
            .frame(width: side, height: side)
            .accessibilityHidden(true)
    }
}

/// The square picture of anything on Start: a cover, the mosaic of a mix, the heart of Lieblingssongs.
struct MusicTVArt: View {
    let entry: MusicTVEntry
    let side: CGFloat

    var body: some View {
        if entry.isFavourites {
            HeartCover(side: side)
        } else if entry.mosaic.showsFour {
            MusicMosaic(images: entry.mosaic, tintKey: entry.tintKey, side: side)
        } else if let images = entry.images ?? entry.mosaic.first {
            CoverImage(urls: images, tintKey: entry.tintKey, side: side, symbol: entry.symbol)
        } else {
            MusicTVNoCover(side: side, symbol: entry.symbol)
        }
    }
}

/// **One cover as pixels**, for the large sleeve and the soft ground made from it (`CoverWash`). Old picture and ground stay
/// until the next ones are ready, so a change goes from picture to picture.
@MainActor
@Observable
final class MusicTVCover {
    private(set) var image: UIImage?
    private(set) var wash: UIImage?
    /// There is none, or it did not come: the grey ground and the bars.
    private(set) var missing = false
    @ObservationIgnored private var loaded: URL?

    func load(_ urls: ImageUrls?) async {
        let address = [urls?.px1200, urls?.px1000, urls?.px600, urls?.px300].compactMap { $0 }.first.flatMap(URL.init(string:))
        // Coming back to a page asks again: the picture that stands stays the same one.
        if let address, address == loaded, wash != nil { return }
        guard let address, let picture = await ImageCache.shared.loadCGImage(address, border: 1200) else {
            guard !Task.isCancelled else { return }
            image = nil; wash = nil; missing = true
            loaded = nil
            return
        }
        guard !Task.isCancelled else { return }
        let cover = UIImage(cgImage: picture)
        missing = false
        image = cover
        await CoverWash.prepare(cover)
        guard !Task.isCancelled else { return }
        wash = CoverWash.cached(for: cover)
        loaded = address
    }
}

/// **The ground of album and player**: the cover's own soft colours, darkened so white text reads on a white cover too.
struct MusicTVGround: View {
    let wash: UIImage?
    let missing: Bool
    let shade: Double
    /// Lieblingssongs: the heart's own colours instead of a cover's.
    var heart = false

    var body: some View {
        ZStack {
            Theme.reason
            if heart {
                LinearGradient(colors: LibraryMetric.heartColors, startPoint: UnitPoint(x: 0.1, y: 0), endPoint: UnitPoint(x: 0.9, y: 1))
            } else if missing {
                LinearGradient(colors: [MusicTVSpec.noCoverTop, Theme.reason], startPoint: .top, endPoint: .bottom).transition(.opacity)
            } else if let wash {
                CoverGroundView(wash: wash).id(ObjectIdentifier(wash)).transition(.opacity)
            }
            Theme.reason.opacity(shade)
        }
        .animation(Theme.motion(SwiftlyMotion.animation(.backdrop)), value: wash.map(ObjectIdentifier.init))
        .animation(Theme.motion(SwiftlyMotion.animation(.backdrop)), value: missing)
        .ignoresSafeArea()
        .allowsHitTesting(false)
        .accessibilityHidden(true)
    }
}

/// What the picture of a page is: a cover, an artist's photo, the heart, four covers of a list without one of its own.
enum MusicTVArtKind: Equatable {
    case cover, person, heart
    case four([ImageUrls], tintKey: String?)
}

/// **The one large picture**, on every detail page and in the player. As large as the room it is given, always square, always with
/// the same corner: an artist's photo too.
struct MusicTVBigCover: View {
    let cover: UIImage?
    let missing: Bool
    var kind = MusicTVArtKind.cover
    /// Another corner while it is on its way out of the pill.
    var corner = MusicTVSpec.sleeveCorner

    var body: some View {
        Theme.raised
            .aspectRatio(1, contentMode: .fit)
            .overlay {
                switch kind {
                case .heart: GeometryReader { room in HeartCover(side: room.size.width, glyph: (room.size.width * MusicTVSpec.sleeveHeart).rounded()) }
                case .four(let images, let tintKey): GeometryReader { room in MusicMosaic(images: images, tintKey: tintKey, side: room.size.width) }
                case .cover, .person:
                    if missing {
                        GeometryReader { room in MusicTVNoCover(side: room.size.width, symbol: kind == .person ? NoCover.person : NoCover.music) }
                    } else if let cover {
                        Image(uiImage: cover).resizable().scaledToFill()
                            .id(ObjectIdentifier(cover))
                            .transition(.opacity)
                    }
                }
            }
            .animation(Theme.motion(SwiftlyMotion.animation(.backdrop)), value: cover.map(ObjectIdentifier.init))
            .clipShape(RoundedRectangle(cornerRadius: corner, style: .continuous))
            .softShadow(corner: MusicTVSpec.sleeveCorner)
            .accessibilityHidden(true)
    }
}

/// **The cover with its name under it**, the same on every detail page, all of it on one middle line. The block has one height: a
/// name of two lines takes the second one from the cover, so the lines below never move.
struct MusicTVSleeve: View {
    let cover: UIImage?
    let missing: Bool
    var kind = MusicTVArtKind.cover
    /// The quiet word above the name ("Künstler-Mix").
    var over: String?
    let title: String
    let artist: String?

    var body: some View {
        ZStack(alignment: .top) {
            VStack(spacing: 0) {
                MusicTVBigCover(cover: cover, missing: missing, kind: kind).padding(.bottom, MusicTVSpec.sleeveToTitle)
                if let over, !over.isEmpty {
                    Text(verbatim: over)
                        .font(MusicTVType.meta)
                        .opacity(MusicTVSpec.onGroundQuiet)
                        .lineLimit(1)
                        .frame(height: MusicTVSpec.overTitle, alignment: .top)
                }
                Text(verbatim: title)
                    .font(MusicTVType.sleeveTitle)
                    .multilineTextAlignment(.center)
                    .lineLimit(2)
                    .layoutPriority(1)
                    .accessibilityAddTraits(.isHeader)
            }
            .frame(width: MusicTVSpec.sleeve, height: MusicTVSpec.sleeveBlock, alignment: .top)
            if let artist, !artist.isEmpty {
                Text(verbatim: artist)
                    .font(MusicTVType.sleeveArtist)
                    .lineLimit(1)
                    .frame(width: MusicTVSpec.sleeve)
                    .offset(y: MusicTVSpec.artistTop - MusicTVSpec.sleeveTop)
            }
        }
        .foregroundStyle(SwiftlyTokens.Colors.textOnGlass.color)
    }
}

/// **The left column of every detail page** (album, playlist, mix, artist): cover, name, line, facts, "Abspielen" as wide as the
/// cover, the small buttons with their words. It stands still while the column beside it scrolls.
struct MusicTVRecord<Play: View, Words: View>: View {
    let art: MusicTVCover
    var kind = MusicTVArtKind.cover
    var over: String?
    let title: String?
    /// The artist under the name; without one the facts take its place.
    var line: String?
    let facts: String?
    @ViewBuilder let play: Play
    /// Up to three `MusicTVWordButton`.
    @ViewBuilder let words: Words

    var body: some View {
        ZStack(alignment: .topLeading) {
            MusicTVSleeve(cover: art.image, missing: art.missing, kind: kind, over: over, title: title ?? "", artist: line)
                .padding(.top, MusicTVSpec.sleeveTop)
            Text(verbatim: facts ?? "")
                .font(MusicTVType.meta)
                .foregroundStyle(SwiftlyTokens.Colors.textOnGlass.color)
                .opacity(MusicTVSpec.onGroundQuiet)
                .lineLimit(1)
                .frame(width: MusicTVSpec.sleeve)
                .padding(.top, line?.isEmpty == false ? MusicTVSpec.metaTop : MusicTVSpec.artistTop)
            if title == nil { MusicTVLate { bars }.transition(.opacity) }
            ZStack(alignment: .topLeading) {
                play.frame(width: MusicTVSpec.sleeve, height: MusicTVSpec.playHeight, alignment: .top)
                HStack(spacing: 0) { words }
                    .frame(width: MusicTVSpec.sleeve, height: MusicTVSpec.wordHeight)
                    .padding(.top, MusicTVSpec.wordTop - MusicTVSpec.playTop)
            }
            .focusSection()
            .padding(.top, MusicTVSpec.playTop)
        }
        .padding(.leading, Theme.edgePage)
    }

    /// Name, artist and facts on their way; the buttons stand already.
    private var bars: some View {
        ZStack(alignment: .top) {
            MusicTVWaitBar(MusicTVSpec.recordTitleBar).padding(.top, MusicTVSpec.recordTitleTop)
            MusicTVWaitBar(MusicTVSpec.recordArtistBar).padding(.top, MusicTVSpec.recordArtistTop)
            MusicTVWaitBar(MusicTVSpec.recordFactsBar).padding(.top, MusicTVSpec.recordFactsTop)
        }
        .frame(width: MusicTVSpec.sleeve)
        .accessibilityHidden(true)
    }
}

/// One bar of a page on its way.
struct MusicTVWaitBar: View {
    private let size: CGSize

    init(_ size: CGSize) { self.size = size }

    var body: some View {
        SwiftlySkeleton(corner: MusicTVSpec.barCorner).frame(width: size.width, height: size.height)
    }
}

/// Shows its content only when the wait is worth telling: a quick answer never flashes a placeholder.
struct MusicTVLate<Content: View>: View {
    @ViewBuilder let content: Content
    @State private var shows = false

    var body: some View {
        content
            .opacity(shows ? 1 : 0)
            .task {
                guard !shows, (try? await Task.sleep(for: MusicTVSpec.placeholderAfter)) != nil else { return }
                withAnimation(Theme.motion(SwiftlyMotion.standard)) { shows = true }
            }
    }
}

// MARK: - Buttons

extension ButtonStyle where Self == SwiftlyButtonStyle {
    /// "Abspielen" of a detail page: as wide as the cover, one step taller than the Player's.
    static func musicTVPlay(loading: Bool) -> SwiftlyButtonStyle {
        SwiftlyButtonStyle(.play, size: .large, loading: loading, look: .app(area: Theme.area), typeface: .app, radius: SwiftlyTVLook.playWide)
    }

    /// The same button without the play sign ("Album holen").
    static func musicTVAsk(loading: Bool) -> SwiftlyButtonStyle {
        SwiftlyButtonStyle(.primary, size: .large, loading: loading, look: .app(area: Theme.area), typeface: .app, radius: SwiftlyTVLook.playWide)
    }
}

/// **A small button with its word under it** (Zufall, Merken, Mehr): the glyph alone at rest, the white surface in focus.
struct MusicTVWordButton: View {
    let symbol: String
    let title: Text
    /// Drawn instead of `symbol` while it is on, in the accent.
    var onSymbol: String?
    var on = false
    let action: () -> Void

    var body: some View {
        Button(action: action) {
            VStack(spacing: SwiftlyTokens.TV.Spacing.xs) {
                ZStack {
                    glyph(symbol).opacity(on && onSymbol != nil ? 0 : 1)
                    if let onSymbol { MusicTVOnGlyph(symbol: onSymbol).opacity(on ? 1 : 0) }
                }
                .frame(height: MusicTVSpec.wordGlyph)
                .animation(SwiftlyMotion.animation(.toggle, reduceMotion: Theme.motionReduced), value: on)
                title.font(MusicTVType.word).lineLimit(1).minimumScaleFactor(0.8)   // token-lint: allow a longer word in Russian
            }
        }
        .buttonStyle(MusicTVWordStyle())
        .frame(maxWidth: .infinity)
        .accessibilityLabel(title)
        .accessibilityAddTraits(on ? .isSelected : [])
    }

    private func glyph(_ name: String) -> some View { Image(icon: name, size: MusicTVSpec.wordGlyph).font(.app(size: MusicTVSpec.wordGlyph)) }
}

/// The accent of a button that is on; dark like the word on the white focus surface.
private struct MusicTVOnGlyph: View {
    let symbol: String
    @Environment(\.isFocused) private var focused

    var body: some View {
        Image(icon: symbol, size: MusicTVSpec.wordGlyph)
            .font(.app(size: MusicTVSpec.wordGlyph))
            .foregroundStyle(focused ? Theme.reason : Theme.accent)
    }
}

private struct MusicTVWordStyle: ButtonStyle {  // lint-components: allow tv focus style, package tv mode pending
    func makeBody(configuration: Configuration) -> some View { Face(configuration: configuration) }

    private struct Face: View {
        let configuration: ButtonStyleConfiguration
        @Environment(\.isFocused) private var focused

        var body: some View {
            configuration.label
                .foregroundStyle(focused ? Theme.reason : SwiftlyTokens.Colors.textOnGlass.color)
                .padding(.horizontal, SwiftlyTokens.TV.Spacing.xs)
                .frame(width: MusicTVSpec.wordWidth, height: MusicTVSpec.wordHeight)
                .background(focused ? SwiftlyPartsTheme.tvFocusWhite : .clear, in: RoundedRectangle(cornerRadius: SwiftlyTVLook.row, style: .continuous))
                .animation(Theme.focusAnimation, value: focused)
        }
    }
}

/// Play and pause at one place: the one that goes shrinks a little while it fades, the other one grows out of it.
struct MusicTVPlayGlyph: View {
    let playing: Bool

    var body: some View {
        ZStack {
            glyph("play.fill", shown: !playing)
            glyph("pause.fill", shown: playing)
        }
        .animation(SwiftlyMotion.animation(.select, reduceMotion: Theme.motionReduced), value: playing)
    }

    private func glyph(_ symbol: String, shown: Bool) -> some View {
        Image(icon: symbol, size: MusicTVSpec.signPlay)
            .font(.app(size: MusicTVSpec.signPlay))
            .foregroundStyle(SwiftlyTokens.Colors.textOnGlass.color)
            .opacity(shown ? 1 : 0)
            .scaleEffect(shown || Theme.motionReduced ? 1 : MusicTVSpec.glyphSwap)
    }
}

// MARK: - Now playing

/// **"Läuft gerade", at the top right**: cover, song and the moving bars, as tall as the top bar. A press opens the player.
struct MusicTVNowPill: View {
    let now: NowPlayingSource
    /// Its cover is out: it is the big one of the player.
    var hollow = false
    let open: () -> Void
    /// Where the cover stands on the screen.
    let moved: (CGRect) -> Void

    var body: some View {
        Button(action: open) {
            HStack(spacing: MusicTVSpec.pillGap) {
                cover
                Text(verbatim: now.title).font(MusicTVType.pillTitle).lineLimit(1)
                MusicTVPillBars()
            }
            .padding(.leading, MusicTVSpec.pillInset)
            .padding(.trailing, MusicTVSpec.pillTrailing)
            .frame(height: MusicTVSpec.pillHeight)
        }
        .buttonStyle(MusicTVPillStyle())
        .frame(maxWidth: MusicTVSpec.pillMost, alignment: .trailing)
        .accessibilityLabel(Text("Läuft gerade"))
        .accessibilityValue(Text(verbatim: [now.title, now.artist].filter { !$0.isEmpty }.joined(separator: ", ")))
    }

    private var cover: some View {
        let shown = now.coverValue
        return ZStack {
            if let image = shown.image {
                Image(uiImage: image).resizable().scaledToFill()
            } else if !shown.pending {
                MusicTVNoCover(side: MusicTVSpec.pillCover)
            } else {
                Theme.raised
            }
        }
        .frame(width: MusicTVSpec.pillCover, height: MusicTVSpec.pillCover)
        .clipShape(RoundedRectangle(cornerRadius: SwiftlyTVLook.nowCoverRadius, style: .continuous))
        .opacity(hollow ? 0 : 1)
        .onGeometryChange(for: CGRect.self) { $0.frame(in: .global) } action: { moved($0) }
    }
}

/// The bars of the pill: the accent at rest, dark with the title on the white focus surface.
private struct MusicTVPillBars: View {
    @Environment(\.isFocused) private var focused

    var body: some View {
        MusicPlayingBars(size: SwiftlyTVLook.tabGlyph).foregroundStyle(focused ? Theme.reason : Theme.accent).accessibilityHidden(true)
    }
}

/// The pill's surface: the tabs' glass at rest, white with dark ink in focus.
private struct MusicTVPillStyle: ButtonStyle {  // lint-components: allow tv focus style, package tv mode pending
    func makeBody(configuration: Configuration) -> some View { Face(configuration: configuration) }

    private struct Face: View {
        let configuration: ButtonStyleConfiguration
        @Environment(\.isFocused) private var focused

        var body: some View {
            configuration.label
                .foregroundStyle(focused ? Theme.reason : SwiftlyTokens.Colors.textOnGlass.color)
                // Glass and white change at once, as in every button: cross-faded they left a bright double rim behind.
                .animation(nil, value: focused)
                .background {
                    ZStack {
                        Color.clear.swiftlyGlass(.knopf, in: Capsule()).opacity(focused ? 0 : 1)
                        if focused { Capsule().fill(SwiftlyPartsTheme.tvFocusWhite).transition(.identity) }
                    }
                    .animation(nil, value: focused)
                }
                .scaleEffect(focused ? SwiftlyPartsTheme.focusScale : 1)
                .animation(Theme.focusAnimation, value: focused)
        }
    }
}

// MARK: - Pages

extension View {
    /// The surface of a pushed page: the whole screen. What the stack proposes there is short of it on the right and at the
    /// bottom (measured 1840 x 1064), and lists ended with a cut line above the edge.
    func musicTVPage() -> some View {
        frame(width: Theme.screenWidth, height: Theme.screenHeight, alignment: .topLeading)
            .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
            .ignoresSafeArea()
    }
}

/// Pill and profile at the top right of a page without the bar, exactly where the bar has them.
struct MusicTVCornerPill: View {
    let playing: PlayerNowPlaying
    let door: MusicTVDoor

    var body: some View {
        MusicTVPillAndProfile(playing: playing, door: door)
            // The drawn line itself: what the page proposes here comes out one safe edge short.
            .frame(width: Theme.screenWidth - Theme.edgePage, alignment: .trailing)
            .focusSection()   // as wide as the page: up from anything at the left finds it too
            .padding(.top, Theme.barTop)
    }
}

/// Empty, offline or failed: the package's page. `takesFocus`: only where nothing else on the screen holds it.
struct MusicTVStatus: View {
    let mode: SwiftlyStatusMode
    let symbol: String
    let title: String
    var text: String?
    var button: String?
    var takesFocus = true
    var perform: () -> Void = {}
    @FocusState private var held: Bool

    var body: some View {
        SwiftlyStatusPage(mode, placement: .page, symbol: Image(icon: symbol), title: Text(verbatim: title), text: text.map { Text(verbatim: $0) },
                          primary: button.map { SwiftlyStatusAction(Text(verbatim: $0), perform: perform) }, look: MusicPartsA.statusLook)
            .environment(\.swiftlyStatusTakesFocus, takesFocus)
            .focused($held)
            .onChange(of: held) { _, now in MusicTVStatusFocus.note(now) }
            .frame(maxWidth: .infinity, maxHeight: .infinity)
    }
}

/// Whether the focus stood on the button of a status page, also right after that button went away.
@MainActor
enum MusicTVStatusFocus {
    private static var held = false
    private static var left = ContinuousClock.now - .seconds(60)
    static var stood: Bool { held || ContinuousClock.now - left < .milliseconds(500) }

    static func note(_ now: Bool) {
        if held, !now { left = .now }
        held = now
    }
}

extension View {
    /// "Erneut versuchen" goes with its page: the page that loads again takes the focus the button had.
    func musicTVRefocus(failed: Bool, free: @escaping () -> Bool, take: @escaping () -> Void) -> some View {
        onChange(of: failed) { was, now in
            guard was, !now else { return }
            Task { @MainActor in await swiftlyTakeFocus(free: free, take) }
        }
    }

    /// The same for a place under the top bar: a server that comes back by itself must not pull the focus out of the bar.
    func musicTVRefocus(place failed: Bool, free: @escaping () -> Bool, take: @escaping () -> Void) -> some View {
        onChange(of: failed) { was, now in
            guard was, !now, MusicTVStatusFocus.stood else { return }
            Task { @MainActor in await swiftlyTakeFocus(free: free, take) }
        }
    }

    /// Why something did not play or a heart sprang back, in the core's words. The page hands it to the one place that shows
    /// notices, so two never stand over each other.
    func musicTVNotice(_ words: String?, dismiss: @escaping () -> Void) -> some View {
        onChange(of: words, initial: true) { _, words in
            guard let words else { return }
            MusicTVPlay.shared.problem = words
            dismiss()
        }
    }
}

// MARK: - Menus

/// One line of a menu on Apple TV. `stays` keeps the panel open: the line leads to the next list in it. `busy` turns a ring
/// where the value stands.
struct MusicTVMenuRow {
    let symbol: String?
    let title: Text
    var value: Text?
    /// A quiet second line: what kind of device it is.
    var detail: Text?
    var selected = false
    var cautionary = false
    var stays = false
    var busy = false
    var enabled = true
    let perform: () -> Void

    var height: CGFloat { detail == nil ? MusicTVSpec.menuRow : MusicTVSpec.menuRowTwo }
}

/// The content of "…" and of the profile: the package's sheet rows in the panel in the middle. Menu closes it.
struct MusicTVMenu: View {
    @Binding var opened: Bool
    let title: Text
    let rows: [MusicTVMenuRow]

    var body: some View {
        VStack(spacing: 0) {
            SwiftlySheetTitle(text: title)
            ForEach(Array(rows.enumerated()), id: \.offset) { at, row in
                if at > 0 { SwiftlySheetLine() }
                SwiftlyRow(mode(row), icon: row.symbol.map { Image(icon: $0, size: SwiftlyPartsTheme.rowIconSize) }, title: row.title,
                           value: row.value, selected: row.selected, look: MusicPartsA.rowLook, action: {
                    if !row.stays { opened = false }
                    row.perform()
                })
            }
            SwiftlySheetEnd { opened = false }
        }
        .focusSection()
    }

    private func mode(_ row: MusicTVMenuRow) -> SwiftlyRowMode {
        if row.cautionary { return .destructive }
        return row.symbol == nil ? .listEntry : .action
    }
}
