import SwiftlyDesign
import SwiftUI

// Where everything of the big player stands, and the way of its cover between the large and the small place. The way from the
// mini player and back is the system's (`swiftlyPlayerCover`). `SheetState` writes the cover's number at the display's full
// rate; what follows it reads it in a small modifier of its own, so a frame re-runs these bodies and nothing they wrap. SwiftUI's
// own animation of such a modifier names no refresh rate, which a ProMotion display answers with 60 Hz.

/// Mixing helpers.
enum SheetMix {
    static func value(_ a: CGFloat, _ b: CGFloat, _ t: CGFloat) -> CGFloat { a + (b - a) * t }

    static func rect(_ a: CGRect, _ b: CGRect, _ t: CGFloat) -> CGRect {
        CGRect(x: value(a.minX, b.minX, t), y: value(a.minY, b.minY, t),
               width: value(a.width, b.width, t), height: value(a.height, b.height, t))
    }

    /// 0 up to `from`, 1 from `to`, linear between.
    static func ramp(_ t: CGFloat, from: CGFloat, to: CGFloat) -> CGFloat {
        min(max((t - from) / max(to - from, 0.0001), 0), 1)
    }
}

/// A plain colour that can be mixed (the tint comes from the cover; the ground is a token).
struct SheetRGB: Equatable, Sendable {
    var red: Double
    var green: Double
    var blue: Double

    init(red: Double, green: Double, blue: Double) {
        self.red = red; self.green = green; self.blue = blue
    }

    /// From a design token (`0xRRGGBBAA`); the alpha is ignored.
    init(token rgba: UInt32) {
        self.init(red: Double((rgba >> 24) & 0xFF) / 255,
                  green: Double((rgba >> 16) & 0xFF) / 255,
                  blue: Double((rgba >> 8) & 0xFF) / 255)
    }

    var color: Color { Color(.sRGB, red: red, green: green, blue: blue, opacity: 1) }   // token-lint: allow tint derived from the cover, not a token

    static func mix(_ a: SheetRGB, _ b: SheetRGB, _ t: Double) -> SheetRGB {
        SheetRGB(red: a.red + (b.red - a.red) * t, green: a.green + (b.green - a.green) * t,
                 blue: a.blue + (b.blue - a.blue) * t)
    }

    /// The sheet ground (token `surface.base`).
    static let ground = SheetRGB(token: SwiftlyDesignTokens.Palette.surfaceBase)
}

#if !os(tvOS)
/// **Where everything stands**, in screen coordinates (origin top left, safe areas included).
struct SheetGeometry: Equatable {
    /// The open player, under the status bar.
    let full: CGRect
    /// The cover in the Wiedergabe view: as wide as the column (the screen minus `columnInset` per side), lower on tall
    /// phones and smaller on short ones (`SheetRows`).
    let bigCover: CGRect
    /// Where the rows of the Wiedergabe stand, counted from the sheet's top edge.
    let rows: SheetRows
    /// The text column: the screen minus `columnInset` per side.
    let column: CGRect
    /// The small cover beside the title while lyrics or the queue show.
    let headCover: CGRect
    /// The safe area at the bottom (the home indicator): the sheet content keeps clear of it.
    let bottomInset: CGFloat
    /// Borderless: the cover runs edge to edge from the top of the sheet.
    let borderless: Bool
    /// Regular width (iPad): the mini player, the cover and the rows stand in a centred column instead of the screen's width.
    let wide: Bool
    /// iPad, the sheet wider than tall: the cover stands left, the rows and the panes in the column on the right.
    let landscape: Bool

    // Measures of draft 7 that have no token yet (listed in the A3 STATUS).
    static let miniSide: CGFloat = MiniLook.side
    static let miniAboveBar: CGFloat = MiniLook.aboveBar
    static let miniCoverSide: CGFloat = MiniLook.coverSide
    static let miniCoverCorner: CGFloat = MiniLook.coverCorner
    static let headCoverSide: CGFloat = 60         // token-lint: allow template: cover beside the title
    /// How the rows are spread: the phone's, or the iPad's (which keeps its grabber).
    let spacing: SheetSpacing
    /// The phone has the header row (close, album, "…") at the top; the iPad keeps the grabber and "…" beside the title.
    var header: Bool { !wide }

    // The rows of the Wiedergabe (see `SheetRows`).
    static let columnInset: CGFloat = 28           // token-lint: allow template: side margin of the big player
    static let infoHeight: CGFloat = 54            // token-lint: allow template: title line 30 + 2 + artist line 22
    static let seekHeight: CGFloat = 48            // token-lint: allow template: bar's touch row and the times under it
    static let transportHeight: CGFloat = SwiftlyPlayerTheme.transport(.phone, compact: false).playBox
    /// Regular width: the mini player's capsule is as wide as the Player's iPad capsule (`SwiftlyMiniTheme.padWidth`).
    static let wideMiniWidth: CGFloat = SwiftlyMiniTheme.padWidth
    /// Regular width: the Wiedergabe's column (cover, rows, panes); the cover is as wide as the column at most.
    static let wideColumnWidth: CGFloat = 520      // token-lint: allow iPad Wiedergabe column, no token yet

    /// Landscape: the space left and right of the cover/column pair.
    static let landscapeMargin: CGFloat = 48       // token-lint: allow iPad landscape Wiedergabe side margin, no token yet
    /// Landscape: the gap between the cover and the right column.
    static let landscapeGap: CGFloat = 56          // token-lint: allow iPad landscape cover to column gap, no token yet
    /// Landscape: the cover is at most this wide (it is also limited by the sheet's height).
    static let landscapeCoverMax: CGFloat = 560    // token-lint: allow iPad landscape cover side, no token yet
    /// Landscape: the right column is at least this wide before the cover gives way.
    static let landscapeColumnMin: CGFloat = 400   // token-lint: allow iPad landscape column, no token yet

    init(size: CGSize, insets: EdgeInsets, borderless: Bool = false, wide: Bool = false) {
        self.borderless = borderless && !wide
        self.wide = wide
        let isLandscape = wide && size.width > size.height
        self.landscape = isLandscape
        spacing = wide ? .pad : .phone
        let width = size.width
        let total = size.height + insets.top + insets.bottom
        // Read the safe area before ignoring it: the sheet starts just under the status bar.
        let top = max(insets.top - 4, 24)
        full = CGRect(x: 0, y: top, width: width, height: total - top)
        bottomInset = insets.bottom
        if isLandscape {
            // Cover left, column right, the pair centred; the cover is also limited by the height below the grabber row.
            let usable = width - 2 * Self.landscapeMargin - Self.landscapeGap
            let tall = full.height - SheetRows.topRow - SheetRows.bottomGap - max(insets.bottom, 0) - 2 * SheetRows.gapMin[0]
            // The floor holds only while the height has room for it; in a short window the cover shrinks instead of overlapping.
            let side = min(max(min(Self.landscapeCoverMax, tall, usable - Self.landscapeColumnMin), SheetRows.coverFloor), max(tall, 0))
            let columnWidth = min(usable - side, Self.wideColumnWidth)
            let pair = side + Self.landscapeGap + columnWidth
            let left = (width - pair) / 2
            let coverY = top + SheetRows.topRow + (full.height - SheetRows.topRow - max(insets.bottom, 0) - SheetRows.bottomGap - side) / 2
            column = CGRect(x: left + side + Self.landscapeGap, y: top, width: columnWidth, height: full.height)
            rows = SheetRows(landscapeHeight: full.height, cover: side, coverTop: coverY - top, bottomInset: insets.bottom)
            bigCover = CGRect(x: left, y: coverY, width: side, height: side)
            // The cover stays where it is while lyrics or the queue show.
            headCover = bigCover
            return
        }
        let columnWidth = wide ? min(width - 2 * Self.columnInset, Self.wideColumnWidth) : width - 2 * Self.columnInset
        let columnSide = (width - columnWidth) / 2
        column = CGRect(x: columnSide, y: top, width: columnWidth, height: full.height)
        rows = SheetRows(height: full.height, columnWidth: self.borderless ? width : column.width, bottomInset: insets.bottom, spacing: spacing)
        bigCover = CGRect(x: (width - rows.cover) / 2, y: borderless ? top : top + rows.coverTop, width: rows.cover, height: rows.cover)
        headCover = CGRect(x: columnSide, y: top + spacing.headTop, width: Self.headCoverSide, height: Self.headCoverSide)
    }

    /// The room above the seek bar for lyrics and queue, counted from the bottom of the sheet (the info row's slot is
    /// part of it: it is empty while the head shows).
    var paneBottomInset: CGFloat { full.height - rows.seekTop }
}

/// **The gaps of the big player** (template `VERTEILUNG.md`). Five gaps: top row to cover, cover to title, title to seek bar,
/// seek bar to transport, transport to bottom row.
struct SheetSpacing: Equatable {
    /// The row at the top: the header, or the grabber's.
    let topRow: CGFloat
    /// The bottom row's distance to the bottom safe area (the device name stands in it).
    let bottomGap: CGFloat
    /// The same where the phone has no home indicator.
    let bottomFlat: CGFloat
    /// How tall the bottom row is: the phone's switch, or the iPad's buttons.
    let actions: CGFloat
    /// From the sheet's top edge to the small cover of lyrics and queue.
    let headTop: CGFloat
    let gap: [CGFloat]
    /// What the gaps give before the cover gets smaller.
    let snug: [CGFloat]
    let least: [CGFloat]
    /// The share of spare height each gap takes.
    let weight: [CGFloat]

    /// Seek bar and transport stand where the thumb knows them from other players (on 874 points the bar at 74.5 %, play at 83 %),
    /// with about the same room above and below; title and switch keep their places.
    static let phone = SheetSpacing(topRow: 48, bottomGap: -8, bottomFlat: 16, actions: 48, headTop: 60, gap: [44, 66, 9, 8, 35], snug: [24, 30, 5, 4, 19],   // token-lint: allow template: gaps of the big player
                                    least: [12, 16, 2, 1, 11], weight: [3, 3, 1, 1, 1])   // token-lint: allow template: gaps of the big player
    static let pad = SheetSpacing(topRow: SheetRows.topRow, bottomGap: SheetRows.bottomGap, bottomFlat: SheetRows.bottomGap, actions: SwiftlyTokens.Size.controlHeight, headTop: 36, gap: [26, 32, 24, 35, 55],   // token-lint: allow template: gaps of the iPad's player
                                  snug: [26, 32, 24, 35, 55], least: SheetRows.gapMin, weight: [1, 2, 1, 1, 2])   // token-lint: allow template: gaps of the iPad's player
}

/// **Where the rows of the Wiedergabe stand** (cover, title row, seek bar, transport, bottom row), counted from the sheet's
/// top edge. A tall phone spreads what is left over the gaps. On a shorter one the gaps close to their snug size first and
/// the cover keeps the column's width; only then the gaps and the cover give way together, so neither gets tiny while the
/// other stays large. The parts keep their size.
struct SheetRows: Equatable {
    let coverTop: CGFloat
    let cover: CGFloat
    let infoTop: CGFloat
    let seekTop: CGFloat
    let transportTop: CGFloat
    let actionsTop: CGFloat

    /// The iPad's grabber row under the status bar.
    static let topRow: CGFloat = 12             // token-lint: allow template: grabber row
    /// The bottom row's distance to the bottom safe area (the device name stands in it).
    static let bottomGap: CGFloat = 28          // token-lint: allow template: bottom row to the home indicator
    /// The cover never gets smaller than this before the gaps shrink below their least size.
    static let coverFloor: CGFloat = 200        // token-lint: allow smallest cover, no token yet
    /// The iPad's least gaps.
    static let gapMin: [CGFloat] = [16, 20, 10, 12, 14]   // token-lint: allow gaps in a short window, no token yet

    /// Landscape (iPad): the info row at the top of the right column, the bottom row at the bottom, seek bar and
    /// transport above it; what lies between info row and seek bar is the room of lyrics and queue.
    init(landscapeHeight height: CGFloat, cover side: CGFloat, coverTop: CGFloat, bottomInset: CGFloat) {
        cover = side
        self.coverTop = coverTop
        infoTop = Self.topRow + SheetSpacing.pad.gap[0]
        actionsTop = height - max(bottomInset, 0) - Self.bottomGap - SheetSpacing.pad.actions
        transportTop = actionsTop - Self.gapMin[4] - SheetGeometry.transportHeight
        seekTop = transportTop - Self.gapMin[3] - SheetGeometry.seekHeight
    }

    init(height: CGFloat, columnWidth: CGFloat, bottomInset: CGFloat, spacing: SheetSpacing) {
        let fixed = spacing.topRow + SheetGeometry.infoHeight + SheetGeometry.seekHeight + SheetGeometry.transportHeight
            + spacing.actions + (bottomInset > 0 ? spacing.bottomGap + bottomInset : spacing.bottomFlat)
        let least = spacing.least.reduce(0, +)
        let normal = spacing.gap.reduce(0, +), snug = spacing.snug.reduce(0, +)
        let spare = height - fixed - columnWidth - normal
        var side = columnWidth
        var gaps = spacing.gap
        if spare >= 0 {
            let weights = spacing.weight.reduce(0, +)
            gaps = zip(spacing.gap, spacing.weight).map { $0 + spare * $1 / weights }
        } else if -spare <= normal - snug {
            let share = -spare / (normal - snug)
            gaps = zip(spacing.gap, spacing.snug).map { $0 - ($0 - $1) * share }
        } else {
            let coverSlack = max(columnWidth - Self.coverFloor, 0)
            let slack = snug - least + coverSlack
            let share = min((-spare - (normal - snug)) / slack, 1)
            side = columnWidth - coverSlack * share
            gaps = zip(spacing.snug, spacing.least).map { $0 - ($0 - $1) * share }
            let over = fixed + side + gaps.reduce(0, +) - height
            if over > 0 {
                // Shorter than any iPhone (a small window): the gaps close, then the cover; the rows never overlap.
                let shrink = max(1 - over / least, 0)
                gaps = gaps.map { $0 * shrink }
                side = min(side, max(height - fixed - gaps.reduce(0, +), 0))
            }
        }
        cover = side
        coverTop = spacing.topRow + gaps[0]
        infoTop = coverTop + side + gaps[1]
        seekTop = infoTop + SheetGeometry.infoHeight + gaps[2]
        transportTop = seekTop + SheetGeometry.seekHeight + gaps[3]
        actionsTop = transportTop + SheetGeometry.transportHeight + gaps[4]
    }
}

// MARK: - Modifiers

/// What the card's ground follows: the finished picture of a cover. Equal while it is the same picture, so a song change
/// fades once, when the new ground is there; until then the old one stays.
struct GroundValue: Equatable {
    let wash: UIImage?

    static func == (a: Self, b: Self) -> Bool { a.wash === b.wash }
}

/// **The player's ground**: the finished picture of the song's cover over the app's own ground, edge to edge.
struct PlayerGround: View {
    let wash: UIImage?

    var body: some View {
        ZStack {
            Theme.reason
            SongFade(value: GroundValue(wash: wash), animation: SwiftlyMotion.crossfade) { CoverGroundView(wash: $0.wash) }
        }
    }
}

/// **The cover's two places**: large under the header, or small beside the title for lyrics and queue. Position, size and corner
/// are mixed per frame; the soft shadow belongs to the big cover only. A new song's cover fades over the old one, nothing moves.
struct SheetCoverFlight: ViewModifier {
    let sheet: SheetState
    let geo: SheetGeometry
    let song: SongCover

    private static let shadowRadius: CGFloat = 24      // token-lint: allow template: shadow of the big cover
    private static let shadowY: CGFloat = 12           // token-lint: allow template: shadow of the big cover
    private static let shadowOpacity: Double = 0.45    // token-lint: allow template: shadow of the big cover
    /// Paused: how much smaller the big cover stands, and how much of its shadow goes (0.45 to 0.25).
    private static let pausedShrink: CGFloat = 0.2    // token-lint: allow template: paused cover
    private static let pausedFade: CGFloat = 0.444     // token-lint: allow template: paused cover's shadow
    /// Corners of the big and of the small cover.
    static let bigCorner: CGFloat = SwiftlyTokens.Radius.tile
    static let headCorner: CGFloat = SwiftlyTokens.Radius.thumb

    func body(content: Content) -> some View {
        // Lying down (iPad) the cover stays where it is with lyrics and queue: it keeps its corner, its shadow and the pause.
        let head = geo.landscape ? 0 : sheet.head
        let r = SheetMix.rect(geo.bigCover, geo.headCover, head)
        let _ = SheetProbe.head(head, cover: r)
        // The cover is laid out once at the size of the open sheet and only scaled and moved per frame
        // (transform, no layout, no new picture size, no new shadow shape). Corner and hairline are divided by
        // the scale so they look the same as before.
        let big = geo.bigCover
        let scale = max(r.width / max(big.width, 1), 0.001)
        // Borderless: no corner and no shadow on the big cover; it gets its corner back as it shrinks into the head row.
        let borderless = geo.borderless
        let corner = (borderless ? Self.headCorner * SheetMix.ramp(head, from: 0, to: 1) : SheetMix.value(Self.bigCorner, Self.headCorner, head)) / scale
        let melt = borderless ? SheetMix.ramp(1 - head, from: 0.4, to: 1) : 0
        let shape = RoundedRectangle(cornerRadius: corner, style: .continuous)
        // Paused, the big cover steps back about its middle; the small one beside the title does not.
        let sunk = (1 - sheet.lift) * (1 - head)
        let shadow = borderless || song.image == nil ? 0
            : SheetMix.ramp(1 - head, from: 0.4, to: 1) * (1 - Self.pausedFade * min(max(sunk, 0), 1))
        SongFade(value: song, animation: SwiftlyMotion.select, opaque: { $0.image != nil }) { song in
            SheetCover(image: song.image, glyph: song.pending ? nil : Self.emptyGlyph)
                .frame(width: big.width, height: big.height)
                .clipShape(shape)
                // Borderless: the lower third runs softly into the ground (the mask only changes with `melt`).
                .modifier(CoverMelt(borderless: borderless, melt: melt))
        }
        // The shadow is a finished picture, drawn once per cover size: a live one is blurred again every frame it scales.
        .background {
            if let picture = Self.shadowPicture(big.size) {
                Image(uiImage: picture).fixedSize().opacity(shadow)
            }
        }
        .frame(width: big.width, height: big.height)
        .scaleEffect(1 - Self.pausedShrink * sunk)
        .scaleEffect(SwiftlyMotion.pressScale(SwiftlyTokens.State.pressedScale, pressed: sheet.coverHeld, reduceMotion: Theme.motionReduced))
        .animation(Theme.pressCurve(sheet.coverHeld), value: sheet.coverHeld)
        .scaleEffect(scale, anchor: .topLeading)
        .offset(x: r.minX, y: r.minY)
        // Reduce Motion sets `head` in one step inside a fade: the cover's place must not run with it.
        .animation(nil, value: sheet.head)
    }

    private static var shadowDrawn: (size: CGSize, picture: UIImage?)?

    /// The big cover's shadow with room for its blur on every side. The caster is a point smaller than the cover that hides it.
    private static func shadowPicture(_ size: CGSize) -> UIImage? {
        guard size.width > 2, size.height > 2 else { return nil }
        if let shadowDrawn, shadowDrawn.size == size { return shadowDrawn.picture }
        let renderer = ImageRenderer(content:
            RoundedRectangle(cornerRadius: bigCorner, style: .continuous).fill(Color.black)   // token-lint: allow shadow caster, hidden by the cover
                .shadow(color: Color.black.opacity(shadowOpacity), radius: shadowRadius, y: shadowY)   // token-lint: allow shadow colour
                .frame(width: size.width - 2, height: size.height - 2)
                .padding(shadowRadius * 3 + shadowY + 1))
        renderer.scale = 2
        let picture = renderer.uiImage
        shadowDrawn = (size, picture)
        return picture
    }

    /// The sound glyph on the big cover's place when the song has none.
    private static let emptyGlyph: CGFloat = 96   // token-lint: allow template: glyph of a missing cover
}

/// A cover picture, or a quiet see-through square, with the sound glyph once it is certain that the song has no cover.
struct SheetCover: View {
    let image: UIImage?
    var glyph: CGFloat?

    var body: some View {
        Group {
            if let image {
                Image(uiImage: image).resizable().scaledToFill()
            } else {
                PlayerInk.white.opacity(0.1)   // token-lint: allow template: place of a missing cover
                    .overlay {
                        if let glyph {
                            Image(icon: "waveform", size: glyph)
                                .font(.app(size: glyph))
                                .foregroundStyle(PlayerInk.white.opacity(glyph < 40 ? 0.6 : 0.35))   // token-lint: allow template: glyph of a missing cover, clearer when small
                        }
                    }
            }
        }
        .accessibilityHidden(true)
    }
}

/// The borderless cover's soft lower edge. Only that style carries the mask: the framed cover has no mask layer at all
/// (`borderless` never changes while the player stands, so the view keeps its identity).
nonisolated private struct CoverMelt: ViewModifier {
    let borderless: Bool
    let melt: CGFloat

    @ViewBuilder func body(content: Content) -> some View {
        if borderless {
            content.mask {
                LinearGradient(stops: [.init(color: .black, location: 0),   // token-lint: allow soft melt of the borderless cover
                                       .init(color: .black, location: 0.62),   // token-lint: allow soft melt of the borderless cover
                                       .init(color: .black.opacity(1 - melt), location: 1)],   // token-lint: allow soft melt of the borderless cover
                               startPoint: .top, endPoint: .bottom)
            }
        } else {
            content
        }
    }
}
#endif
