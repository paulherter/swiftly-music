import SwiftlyDesign
import SwiftUI

/// **The measures of the wide layout** (iPad and Mac; template „Music-Gross-2026-12", `breit.py`), in points of the iPad page.
/// The Mac draws the same page at 88 % (`MacScale`), so a value that is meant on the Mac's screen goes through `screen(_:)`.
@MainActor
enum WideMetric {
    #if targetEnvironment(macCatalyst)
    static let desktop = true
    static let scale = MacScale.factor
    #else
    static let desktop = false
    static let scale: CGFloat = 1
    #endif

    /// Points on the screen, as points of the layout.
    static func screen(_ value: CGFloat) -> CGFloat { value / scale }

    /// One margin everywhere: to every edge of the window, and between top row, column and player.
    static let margin = SwiftlyTokens.Spacing.lg
    /// A page's own margin: wider than the window's, so tiles, titles and lists stand calmly in it.
    static let pageMargin = SwiftlyTokens.Spacing.pageWide
    /// The profile picture in its place of the row: as tall as the row on the iPad, as in the Player; smaller on the Mac.
    static let profile = desktop ? SwiftlyTopRow.pictureMac : SwiftlyTopRow.height
    /// It holds the whole library, so a name has room for a few words.
    static let sidebar: CGFloat = desktop ? 292 : 280   // token-lint: allow sidebar with the library
    static let libraryRow: CGFloat = 56                             // token-lint: allow template: row of the sidebar's library
    static let playlistCover = SwiftlyTokens.Size.controlHeight

    // The search row.
    static let rowTop: CGFloat = desktop ? margin : 30              // token-lint: allow template: search row under the top edge
    static let rowHeight = SwiftlyTokens.Size.searchField
    /// The search row to a page's first line.
    static let rowBottom: CGFloat = margin           // token-lint: allow template: album's cover at 80 and 106
    /// What every page keeps free at its top.
    static let topRoom = rowTop + rowHeight + rowBottom
    /// Start stands a little lower than an album's cover.
    static let startTop: CGFloat = 11.5               // token-lint: allow template: tiles 38 and 34 under the search row
    static let topFade: CGFloat = 118                               // token-lint: allow template: run-out under the search field
    static let bottomFade: CGFloat = 132                            // token-lint: allow template: run-out behind the player

    // Rails.
    static let tile = Theme.railsWidth(wide: true)
    static let playMark: CGFloat = 42                               // token-lint: allow template: play mark on a tile
    static let playInset: CGFloat = 10                              // token-lint: allow template: play mark from the cover's edges

    // A page of tiles or songs under a title.
    static let titleRise: CGFloat = 3                // token-lint: allow template: title at 112 and 102
    static let titleRow: CGFloat = 46                               // token-lint: allow template: title to the next line
    static let countRow = SwiftlyTokens.Spacing.xl
    static let toolRow: CGFloat = 52                                // token-lint: allow template: chips to the content
    static let tool = SwiftlyTokens.Size.chipHeight
    static let toolGlyph: CGFloat = 17                              // token-lint: allow template: glyph of the round button
    static let tileGap = Theme.tileSpacing
    static let gridRow = SwiftlyTokens.Spacing.lg
    /// The two lines under a tile, for placeholders.
    static let captions: CGFloat = 46                               // token-lint: allow template: tile to the next row

    // A song with its cover.
    static let albumColumnFrom: CGFloat = 720                       // token-lint: allow template: from here a row names its album
    static let songRow: CGFloat = 56                                // token-lint: allow template: song row
    static let songCover = SwiftlyTokens.Size.controlHeight

    /// The number in front of a song: "1000" needs more room.
    static func numberColumn(count: Int) -> CGFloat { count >= 1000 ? 58 : 52 }   // token-lint: allow template: number column

    // A page with a head: album, playlist, artist, mix.
    /// The head stands clear of the search row, with a smaller cover.
    static let headTop: CGFloat = SwiftlyTokens.Spacing.xl
    static let coverMost: CGFloat = 340                             // token-lint: allow template: album cover at most
    static let coverShare: CGFloat = 0.27                            // token-lint: allow template: album cover as a share of the page
    static let signInTop: CGFloat = desktop ? 112 : SignInWide.columnTop   // token-lint: allow title of a sign-in page in the Mac's window
    static let columnGap: CGFloat = 56                              // token-lint: allow template: cover column to songs
    static let buttonToRow = SwiftlyTokens.Spacing.md                // the white button to the four actions
    static let headCover: CGFloat = 232                             // token-lint: allow template: picture over the songs
    static let headShare: CGFloat = 0.3                             // token-lint: allow picture as a share of a narrow page
    static let headLeast: CGFloat = 200                             // token-lint: allow name, facts and buttons beside the picture
    static let headGap = SwiftlyTokens.Spacing.gridRow              // picture to words, head to songs
    static let headTitle: CGFloat = 30                              // token-lint: allow template: name beside the picture
    /// The row over the content while the server does not answer.
    static let outage = SwiftlyTokens.Size.controlHeight
    static let moreTop: CGFloat = 30                                // token-lint: allow template: songs to "Mehr von"

    // The floating player.
    static let bar = SwiftlyTokens.Size.playerBar
        static let barBottom = margin
    static let capsuleMost = SwiftlyMiniTheme.padWidth
    static let clearance = SwiftlyTokens.Spacing.xl

    // The column on the right: it stands free under the top row, over the player.
    static let column: CGFloat = desktop ? 352 : 328                                // token-lint: allow template: song, lyrics, queue
    static let columnInset = SwiftlyTokens.Spacing.sm
    /// What the page gives it: the column, its margin, and a little air for the rails that run out beside it.
    static let columnRoom = column + margin + SwiftlyTokens.Spacing.sm
    /// Room for the window's three buttons while the sidebar is folded.
    static let lights: CGFloat = 76                                 // token-lint: allow the system's window buttons

    // The small windows, and the settings. The settings stand outside `MacScale`: one size on iPad and Mac.
    static let window: CGFloat = 400                                // token-lint: allow template: window with a field
    static let windowCorner: CGFloat = 28                           // token-lint: allow template: window with a field
    static let windowDrop: CGFloat = 0.24                           // token-lint: allow template: upper quarter
    static let headerWindow: CGFloat = 290                          // token-lint: allow template: window for a header
    static let confirmWidth: CGFloat = 320                          // token-lint: allow template: question before something is lost
    static let confirmHeight: CGFloat = 196                         // token-lint: allow template: question before something is lost
    static let settings: CGFloat = desktop ? 680 : 854                              // token-lint: allow template: right column of the profile
    static let settingsRead = Theme.readWidth - 2 * margin          // licences and news
    static let settingsButton: CGFloat = 364                        // token-lint: allow template: button in the right column
    static let band: CGFloat = 30                                   // token-lint: allow the slider's own strip
    static let bandTrack: CGFloat = 238                             // token-lint: allow template: track 216 and the handle's two halves
    static let bandInset: CGFloat = 17                              // token-lint: allow template: first band 32 from the edge
    static let equalizer: CGFloat = 328                             // token-lint: allow template: surface of the ten bands
    static let newsGlyph: CGFloat = 26                              // token-lint: allow template: glyph column of a line under "Was ist neu"
    static let newsRow: CGFloat = 42                                // token-lint: allow template: line to line under "Was ist neu"

    // Menus and windows over the page.
    static let menu: CGFloat = 300                                  // token-lint: allow template: menu of a song, a page, the player
    static let menuProfile: CGFloat = 312                           // token-lint: allow template: rows of 296
    static let menuNarrow: CGFloat = 260                            // token-lint: allow template: artists of a line
    static let menuDevices: CGFloat = 320                           // token-lint: allow template: devices
    static let picker = CGSize(width: 420, height: 560)             // token-lint: allow template: "Zu Playlist hinzufügen"
    static let pickerAir: CGFloat = 80                              // token-lint: allow template: window over and under it together
    static let pickerDrop: CGFloat = 0.12                           // token-lint: allow template: window from the iPad's upper edge
    static let pickerRow: CGFloat = 60                              // token-lint: allow template: row of a window

    static func coverSide(page: CGFloat) -> CGFloat { min(coverMost, page * coverShare) }
    /// Never lower than name and buttons beside it.
    static func headSide(page: CGFloat) -> CGFloat { min(headCover, max(page * headShare, headLeast)) }

    /// **The width of a rail's tiles, the one rule for every rail**: 172, or exactly four in a column narrower than that needs,
    /// three where four would be too small to read (an 11 inch iPad held upright).
    static func railTile(column: CGFloat) -> CGFloat {
        guard column > 0, column < 760 else { return tile }   // token-lint: allow template: right column of an iPad
        let count: CGFloat = column < 620 ? 3 : 4    // token-lint: allow template: right column of an upright iPad
        return max(((column - (count - 1) * tileGap) / count).rounded(.down), 0)
    }

    /// Tiles from 172, filling the width.
    static func columns(width: CGFloat, least: CGFloat) -> (count: Int, side: CGFloat) {
        let count = max(Int(((width + tileGap) / (least + tileGap)).rounded(.down)), 1)
        return (count, max((width - tileGap * CGFloat(count - 1)) / CGFloat(count), 0))
    }
}

/// **What stands where at a window's width.** All limits are the template's, in points on the screen.
struct WideLayout: Equatable {
    /// The sidebar is not beside the page; a button in the search row lays it over the page.
    let sidebarFolded: Bool
    /// The column stands beside the page.
    let columnBeside: Bool
    /// The Mac's column has no room beside the page; a button in the player lays it over the page. The iPad opens its big player instead.
    let columnOver: Bool
    let page: CGFloat
    let barWidth: CGFloat
    let bar: WideBarRules

    @MainActor
    init(width: CGFloat, column: Bool) {
        let onScreen = width * WideMetric.scale
        let roomy = onScreen >= (WideMetric.desktop ? 1040 : 1160)   // token-lint: allow from here three columns stand side by side
        columnBeside = column && roomy
        columnOver = WideMetric.desktop && column && !roomy
        sidebarFolded = WideMetric.desktop && onScreen < 760   // token-lint: allow window too narrow for the library beside the page
        page = max(width - (sidebarFolded ? 0 : WideMetric.sidebar) - (columnBeside ? WideMetric.columnRoom : 0), 0)
        // The player lies under the whole window, sidebar and column included.
        let room = max(width - 2 * WideMetric.margin, 0)
        bar = WideBarRules(width: room * WideMetric.scale, desktop: WideMetric.desktop)
        barWidth = bar.capsule ? min(room, WideMetric.capsuleMost) : room
    }
}

/// **What the floating player leaves out as it gets narrower**; everything left out stands in its "…" menu.
/// The volume never goes: first shuffle and repeat make room, then the slider becomes the loudspeaker with a slider over it.
struct WideBarRules: Equatable {
    /// The slider stands in the bar; else the loudspeaker brings it up under the pointer.
    let slider: Bool
    let heart: Bool
    /// Shuffle and repeat.
    let extras: Bool
    /// The name of another device has room.
    let named: Bool
    /// Too narrow for the bar: the Player's capsule.
    let capsule: Bool

    init(width: CGFloat, desktop: Bool) {
        // The Mac's slider takes room the iPad has for shuffle and repeat.
        extras = width >= (desktop ? 880 : 800)    // token-lint: allow narrowing rule
        named = width >= (desktop ? 880 : 980)    // token-lint: allow narrowing rule: room beside lyrics and queue
        slider = width >= 860    // token-lint: allow narrowing rule
        heart = width >= 680    // token-lint: allow narrowing rule
        capsule = width < 600    // token-lint: allow template: narrowing rule
    }
}

/// The pointer's hover, only on the Mac: on the iPad a hover would stay behind after a touch.
struct WideHover: ViewModifier {
    @Binding var on: Bool

    func body(content: Content) -> some View {
        if WideMetric.desktop {
            #if DEBUG
            if MusicProofPointer.runs { content.modifier(MusicProofPointer(on: $on)) } else { content.onHover { on = $0; ListScriptCount.hovers += 1 } }
            #else
            content.onHover { on = $0 }
            #endif
        } else {
            content
        }
    }
}

#if DEBUG
/// A scripted run (`-MusicProofClicks`): the app sits in the background, where no pointer reaches it, so the script says where it stands.
struct MusicProofPointer: ViewModifier {
    static let runs = UserDefaults.standard.string(forKey: "MusicProofClicks") != nil
    static let moved = Notification.Name("MusicProofPointer")
    @Binding var on: Bool
    @State private var frame = CGRect.zero

    func body(content: Content) -> some View {
        content
            .onGeometryChange(for: CGRect.self) { $0.frame(in: .global) } action: { frame = $0 }
            .onReceive(NotificationCenter.default.publisher(for: Self.moved)) { note in
                let inside = (note.object as? CGPoint).map(frame.contains) ?? false
                if inside != on { on = inside }
            }
    }
}
#endif

/// The page runs out into the dark: under the search field once it has scrolled, behind the floating player always.
struct WideFade: View {
    let edge: VerticalEdge
    /// Nothing stays readable in the strip under the bar.
    private var solid: CGFloat { edge == .bottom ? (WideMetric.barBottom + SwiftlyTokens.Spacing.sm) / WideMetric.bottomFade : 0 }

    var body: some View {
        let ground = Theme.reason
        LinearGradient(stops: [.init(color: ground, location: 0), .init(color: ground, location: solid),
                               .init(color: ground.opacity(0.8), location: 0.45),   // token-lint: allow template: run-out
                               .init(color: ground.opacity(0), location: 1)],
                       startPoint: edge == .top ? .top : .bottom, endPoint: edge == .top ? .bottom : .top)
            .frame(height: edge == .top ? WideMetric.topFade : WideMetric.bottomFade)
            .allowsHitTesting(false)
            .accessibilityHidden(true)
    }
}

/// A round glass button (40; 32 beside the chips): the search row, a page's tools and the big player. `on`: the lighter surface of an open pane.
struct WideGlassButton: View {
    let symbol: String
    let label: Text
    var glyph: CGFloat = 20   // token-lint: allow template: glyph of a round button
    var on = false
    var side = SwiftlyTokens.Size.playerGlass
    /// Its work runs: a ring stands in for the glyph.
    var busy = false
    var ink = SwiftlyTokens.Colors.textOnGlass.color
    let action: () -> Void

    var body: some View {
        Button(action: action) {
            Group {
                if busy { SwiftlySpinner(color: SwiftlyTokens.Colors.textOnGlass.color) } else { Image(icon: symbol, size: glyph).font(.app(size: glyph)) }
            }
                .foregroundStyle(ink)
                .frame(width: side, height: side)
                .background(on ? SwiftlyTokens.Colors.glassPlayerOpen.color : .clear, in: Circle())
                .swiftlyGlass(.knopf, in: Circle())
                .contentShape(Circle().inset(by: -(SwiftlyTokens.Size.controlHeight - side) / 2))
        }
        .buttonStyle(Theme.PressButton())
        .disabled(busy)
        .accessibilityLabel(label)
        .accessibilityAddTraits(on ? .isSelected : [])
    }
}

extension View {
    /// A button that stands in its place but does nothing now, as faint as the template has it.
    func wideOff() -> some View {
        opacity(SwiftlyTokens.State.disabledOpacity)
            .allowsHitTesting(false)
            .accessibilityHidden(true)
    }
}
