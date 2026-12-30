import SwiftUI
import SwiftlyDesign
import SwiftlyMusicCore

/// Measures of the approved Apple TV design (`Music-Gross-2026-12/tv.py`, 1920 x 1080) that the Player's `Theme` does not have.
/// What the Player already names (edges, bar, tile gap, rail header) comes from there.
enum MusicTVSpec {
    // Start
    /// **The one width of every tile**, on Start, in grids, rails, hits; gaps and columns follow from it.
    static let tile: CGFloat = 252                 // token-lint: allow drawn square tile, as high as the Player's landscape tile
    /// The corner of the square tile (the tile's own), for its placeholder and the genre cards beside it.
    static let tileCorner = SwiftlyTileMetrics.radius(.square, .tv)
    /// Name and second line of a tile at rest, over the page's ground.
    static let tileTitleRest = 0.78                // token-lint: allow drawn: 193 on the ground
    static let tileLineRest = 0.66                 // token-lint: allow drawn: 165 on the ground
    static let railStrip: CGFloat = 348            // token-lint: allow tile with its two caption lines
    static let railPitch: CGFloat = 483            // token-lint: allow drawn distance of two rail titles (546 to 1021)
    static let firstPictureTop: CGFloat = 625      // token-lint: allow drawn top of the first row's pictures
    static let heroCover: CGFloat = 400            // token-lint: allow drawn hero cover
    static let heroCoverTop: CGFloat = 164         // token-lint: allow drawn hero cover
    static let heroCoverLeading: CGFloat = 1440    // token-lint: allow drawn hero cover
    static let heroMetaTop: CGFloat = 304          // token-lint: allow drawn line under the title
    static let washWidth: CGFloat = 1180           // token-lint: allow the Player's TV backdrop size
    static let washHeight: CGFloat = 700           // token-lint: allow the Player's TV backdrop size
    /// How bright the cover's tone is behind the Start page.
    static let toneValue: Double = 0.13            // token-lint: allow drawn page tone

    // Grids: six tiles from edge to edge, the gap is what is left between them
    static let gridColumns = 6
    static var gridGap: CGFloat { (contentWidth - CGFloat(gridColumns) * tile) / CGFloat(gridColumns - 1) }
    static var contentWidth: CGFloat { Theme.screenWidth - 2 * Theme.edgePage }
    static let gridPitch: CGFloat = 386            // token-lint: allow drawn distance of two rows
    static let artistPitch: CGFloat = 340          // token-lint: allow drawn: one caption line
    static let gridTop: CGFloat = 324              // token-lint: allow drawn first row under the capsules
    static let plainGridTop: CGFloat = 240         // token-lint: allow drawn first row under a title alone
    static let songsTop: CGFloat = 310             // token-lint: allow drawn first row of Bibliothek > Songs
    static let capsuleArrow: CGFloat = 18          // token-lint: allow drawn arrow behind the order
    static let pageGlow: CGFloat = 270             // token-lint: allow drawn height of the tone behind the top bar
    static let pageGlowReach: CGFloat = 0.7        // token-lint: allow drawn: from the middle to where it ends, as a share of the width
    static let pageGlowValue: Double = 0.28        // token-lint: allow drawn brightness of that tone in the middle (71)
    static let headTop: CGFloat = 80               // token-lint: allow drawn title of a list page
    static let headMetaTop: CGFloat = 146          // token-lint: allow drawn line under it
    static let headButtonTop: CGFloat = 200        // token-lint: allow drawn "Genre-Mix"
    static let headWidth: CGFloat = 1272           // token-lint: allow up to the pill

    // "Weiterhören": cards, three in a row and two rows, one block of its own height
    static let startTile: CGFloat = 260            // token-lint: allow drawn cover in a row of Start
    static let startTileGap: CGFloat = 40          // token-lint: allow drawn: tiles every 300
    static let cards = 6
    static let cardColumns = 3
    static let cardWidth: CGFloat = 572            // token-lint: allow drawn card
    static let cardHeight: CGFloat = 128           // token-lint: allow drawn card
    static let cardGap: CGFloat = 22               // token-lint: allow drawn: cards every 594
    static let cardRowGap: CGFloat = 24            // token-lint: allow drawn: rows every 152
    static let cardCover: CGFloat = 100            // token-lint: allow drawn cover in the card
    static let cardInset: CGFloat = 14             // token-lint: allow drawn cover in the card
    static let cardWords: CGFloat = 24             // token-lint: allow drawn words beside it
    static let cardTrailing: CGFloat = 28          // token-lint: allow drawn words beside it
    /// From "Weiterhören" to the next heading.
    static let cardsBlock: CGFloat = 392           // token-lint: allow drawn: 542 to 934
    /// The filters of Bibliothek and Suche.
    static let filterTop: CGFloat = 196            // token-lint: allow drawn filters

    // Song rows with a cover
    static let coverRow: CGFloat = 88              // token-lint: allow drawn row
    static let coverRowCover: CGFloat = 64         // token-lint: allow drawn row
    static let coverRowInset: CGFloat = 12         // token-lint: allow drawn row
    static let coverRowPitch: CGFloat = 106         // token-lint: allow drawn distance beside a sleeve
    static let coverRowPitchWide: CGFloat = 106     // token-lint: allow drawn distance on a page of its own
    static let coverRowNumberWide: CGFloat = 92   // token-lint: allow four digits instead of three

    // Genre tiles
    static let genreColumns = 3
    static let genreHeight: CGFloat = 140          // token-lint: allow drawn genre tile
    static let genreGlyph: CGFloat = 116           // token-lint: allow drawn cover in the genre tile
    static let genreSign: CGFloat = 72             // token-lint: allow sign of a genre without a cover, inside the cover's box
    static let genreSignRest = 0.3
    static let genreGap: CGFloat = 30              // token-lint: allow drawn genre tile
    static let genreInset: CGFloat = 32            // token-lint: allow drawn name in the tile

    // Search: the Player's keyboard at the left (`SearchLayout`), the hits beside it
    static let hitsSongsLead: CGFloat = 12         // token-lint: allow drawn heading over the rows beside the top hit
    static let hitsSongPitch: CGFloat = 100        // token-lint: allow drawn distance of the songs beside it
    static let hitsTop: CGFloat = 296              // token-lint: allow drawn first heading under the capsules
    static let hitsGrowth: CGFloat = 30            // token-lint: allow room for a focused tile at the left edge
    static var hitsWidth: CGFloat { Theme.screenWidth - Theme.edgePage - SearchLayout.historyLeft }
    static let topHitWidth: CGFloat = 312          // token-lint: allow drawn: the songs begin beside the top hit
    static let topHitSongs = 3
    static let hitsColumns = 4
    static let recentsTitle: CGFloat = 72          // token-lint: allow drawn: 220 to 280, and 396 to 456
    static let recentsRow: CGFloat = 116           // token-lint: allow drawn: 280 to 396
    static let hitsBlock: CGFloat = 448            // token-lint: allow drawn distance of two headings

    // Artist
    static let railTileGap: CGFloat = 49.6           // token-lint: allow drawn: tiles of 252 every 277
    static let railBlock: CGFloat = 458            // token-lint: allow drawn distance of two headings: 64 + 386
    static let railTitle: CGFloat = 72             // token-lint: allow drawn heading to tiles
    static let railGrowth: CGFloat = 20            // token-lint: allow room for the focused tile at the column's left edge
    static let topSongsTitle: CGFloat = 64         // token-lint: allow drawn heading to rows
    static let topSongsAfter: CGFloat = 36         // token-lint: allow drawn rows to the next heading
    static let topSongs = 4

    // The sleeve column of album and player
    static let sleeve: CGFloat = 500               // token-lint: allow drawn sleeve
    static let sleeveTop: CGFloat = 60             // token-lint: allow drawn sleeve
    /// The heart on the sleeve of Lieblingssongs: larger than on a tile (drawn 256 on 584).
    static let sleeveHeart: CGFloat = 0.43
    static let sleeveCorner: CGFloat = SwiftlyTVLook.sleeve          // token-lint: allow drawn sleeve
    /// Sleeve, gap and title together: a name of two lines takes its second line from the sleeve.
    static let sleeveBlock: CGFloat = 592          // token-lint: allow drawn: 96 to 776
    static let sleeveToTitle: CGFloat = 26         // token-lint: allow drawn: 680 to 712
    static let overTitle: CGFloat = 40             // token-lint: allow drawn line "Künstler-Mix" above the name
    static let artistTop: CGFloat = 654            // token-lint: allow drawn artist line
    static let metaTop: CGFloat = 696              // token-lint: allow drawn facts line
    /// "Abspielen" is as wide as the cover and stands under it, the small buttons with their words below.
    static let playHeight: CGFloat = 88            // token-lint: allow drawn "Abspielen"
    static let playTop: CGFloat = 760              // token-lint: allow drawn "Abspielen"
    static let wordTop: CGFloat = 868              // token-lint: allow drawn: the glyph at 884, its focus surface 16 above
    static let wordHeight: CGFloat = 108           // token-lint: allow drawn small button with a word
    static let wordWidth: CGFloat = 166            // token-lint: allow drawn: three in the cover's width
    static let wordGlyph: CGFloat = 38             // token-lint: allow drawn glyph

    // The column beside the sleeve
    static let columnLeading: CGFloat = 700        // token-lint: allow drawn song list
    static let columnWidth: CGFloat = 1140         // token-lint: allow drawn song list
    static let columnInset: CGFloat = 32           // token-lint: allow drawn row inset
    /// From one song to the next: the row and the gap under it.
    static let songPitch: CGFloat = 106            // token-lint: allow drawn distance of two songs
    /// Headings and tiles beside a sleeve begin with the cover of a song row, not with its surface.
    static let columnHead: CGFloat = 12            // token-lint: allow drawn: 712 beside 700
    static let artistShelfTop: CGFloat = 160       // token-lint: allow drawn first heading of an artist
    static let artistSongPitch: CGFloat = 100      // token-lint: allow drawn distance of the Top-Songs
    static let songTop: CGFloat = 172              // token-lint: allow drawn first row
    static let songRow: CGFloat = 88               // token-lint: allow drawn row
    static let songNumber: CGFloat = 66            // token-lint: allow drawn: number centred at 46
    static let listFadeTop: CGFloat = 24           // token-lint: allow soft edge above the first row

    // The pill "läuft gerade"
    static let pillHeight = SwiftlyTVLook.barHeight
    static let pillCover = SwiftlyTVLook.nowCover
    static let pillInset: CGFloat = 18             // token-lint: allow drawn pill
    static let pillGap: CGFloat = 16               // token-lint: allow drawn pill

    static let pillTrailing: CGFloat = 26          // token-lint: allow drawn pill
    /// A long title runs out here, clear of the tabs.
    static let pillMost: CGFloat = 520             // token-lint: allow room beside the tabs

    // Player: the cover in the middle, or at the left with the lyrics or the queue beside it
    static let cover: CGFloat = 700                // token-lint: allow drawn cover
    static let coverTop: CGFloat = 84              // token-lint: allow drawn cover
    static let coverBeside: CGFloat = 620          // token-lint: allow drawn cover
    static let coverBesideTop: CGFloat = 124       // token-lint: allow drawn cover
    static let besideLeading: CGFloat = 820        // token-lint: allow drawn heading and lyrics
    static let besideWidth: CGFloat = 1020         // token-lint: allow drawn: to the edge at 1840
    static let queueLeading: CGFloat = 808         // token-lint: allow drawn queue rows
    static let queueWidth: CGFloat = 1032          // token-lint: allow drawn queue rows
    static let barLeading: CGFloat = 200           // token-lint: allow drawn time bar, the times outside
    static let barWidth: CGFloat = 1520            // token-lint: allow drawn time bar
    static let timeHeight: CGFloat = 36            // token-lint: allow drawn times
    static let songNameTop: CGFloat = 918          // token-lint: allow drawn title at the bottom left
    static let songNameWidth: CGFloat = 488        // token-lint: allow drawn: the plus beside it ends before the shuffle
    static let songNameToPlus: CGFloat = 24        // token-lint: allow drawn
    /// The free glyphs (font sizes; the drawn edges are a little smaller).
    static let signMiddle: CGFloat = 962           // token-lint: allow drawn middle of the row
    static let signBox: CGFloat = 80               // token-lint: allow the field a glyph has for the focus
    /// The sizes at rest: what counts is the one the remote is on, `signFocus` larger (52, 34, 28, 30).
    static let signPlus: CGFloat = 25              // token-lint: allow drawn plus
    static let signMode: CGFloat = 23              // token-lint: allow drawn, the quietest of the row
    static let signSkip: CGFloat = 28              // token-lint: allow drawn, two thirds of the middle one
    static let signPlay: CGFloat = 42              // token-lint: allow drawn middle one
    static let signModeOff: CGFloat = 184          // token-lint: allow drawn distance from the middle
    static let signSkipOff: CGFloat = 98          // token-lint: allow drawn distance from the middle
    static let signFocus: CGFloat = 1.22           // token-lint: allow drawn growth of the glyph the remote is on
    static let signBeside = 0.55
    static let signModeRest = 0.8
    static let groupHeight: CGFloat = 64           // token-lint: allow drawn glass group
    static let groupStep: CGFloat = 70             // token-lint: allow drawn: one glyph's part of it
    static let groupTop: CGFloat = 930             // token-lint: allow drawn glass group
    static let groupGlyph: CGFloat = 25            // token-lint: allow drawn glyph
    static let barTop: CGFloat = 860               // token-lint: allow drawn time bar
    static let barField: CGFloat = 60              // token-lint: allow height of the time bar for the focus
    /// The Player's own jumps with the remote.
    static let seekBack: Double = 10
    static let seekForward: Double = 30
    /// Nobody touched the remote for this long: the value of the Player's TV player (`Sources/tvOS/PlayerScreen.swift`).
    static let restAfter: Duration = .seconds(8)   // token-lint: allow a waiting time, not a visual value
    static let lyricsLeading: CGFloat = 820        // token-lint: allow drawn lyrics
    static let lyricsTop: CGFloat = 56             // token-lint: allow drawn lyrics
    static let lyricsSize: CGFloat = 56            // token-lint: allow drawn lyrics
    static let lyricsSizeRest: CGFloat = 62        // token-lint: allow drawn lyrics at rest
    static let lyricsBottom: CGFloat = 812         // token-lint: allow drawn lyrics
    static let lyricsBottomRest: CGFloat = 900    // token-lint: allow drawn lyrics at rest
    static let lyricsWidth: CGFloat = 1040         // token-lint: allow drawn lyrics
    /// The lit line stands at two fifths of the height.
    static let lyricsAnchor: CGFloat = 0.4
    static let lyricsSung = 0.5
    static let lyricsComing = 0.62
    static let queueTop: CGFloat = 72              // token-lint: allow drawn queue heading
    static let queueRowsTop: CGFloat = 140         // token-lint: allow drawn queue
    static let queueRow: CGFloat = 88             // token-lint: allow drawn queue
    static let queueGap: CGFloat = 12               // token-lint: allow drawn queue
    static let queueCover: CGFloat = 64            // token-lint: allow drawn queue
    static let queueBottom: CGFloat = 812          // token-lint: allow drawn: seven rows, the last one fading
    static let queueFade: CGFloat = 122            // token-lint: allow two rows

    // Menus, panels, questions
    static let menuRow: CGFloat = 76               // token-lint: allow drawn menu row
    static let menuWidth: CGFloat = 560            // token-lint: allow drawn menu of an album
    static let menuInset: CGFloat = 24             // token-lint: allow drawn row inset
    static let menuGlyph: CGFloat = 36             // token-lint: allow drawn glyph
    static let menuGlyphSlot: CGFloat = 36         // token-lint: allow drawn glyph column
    static let menuRowTwo: CGFloat = 92            // token-lint: allow drawn row with a second line
    static let menuTitle: CGFloat = 54             // token-lint: allow drawn quiet title over the rows
    static let menuPad: CGFloat = 12               // token-lint: allow drawn: the panel's corner less this is the row's
    static let menuVeil = 0.32
    /// "Mehr" of an album: beside its button, so cover and title stay free.
    static let menuRecordLeading: CGFloat = 604    // token-lint: allow drawn menu
    static let menuRecordBottom: CGFloat = 978     // token-lint: allow drawn menu
    static let menuPlayerBottom: CGFloat = 818     // token-lint: allow drawn menu over the time bar
    /// A menu longer than this scrolls.
    static let menuMax: CGFloat = 840              // token-lint: allow ten rows
    static let panelWidth: CGFloat = 800           // token-lint: allow drawn panel
    static let panelCorner: CGFloat = SwiftlyTVLook.card           // token-lint: allow drawn panel
    static let panelInset: CGFloat = 48            // token-lint: allow drawn panel
    static let panelCover: CGFloat = 140           // token-lint: allow drawn cover of "Läuft auf"
    static let panelCoverCorner: CGFloat = 32      // token-lint: allow drawn cover of "Läuft auf"
    static let panelSafeButton: CGFloat = 254      // token-lint: allow drawn "Abbrechen"
    static let pickHeight: CGFloat = 860           // token-lint: allow drawn "Zu Playlist hinzufügen"
    static let pickHead: CGFloat = 110             // token-lint: allow drawn title over the rows
    static let pickRow: CGFloat = 108              // token-lint: allow drawn playlist row
    static let pickRowGap: CGFloat = 4             // token-lint: allow drawn: rows every 112
    static let pickInset: CGFloat = 24             // token-lint: allow drawn playlist row
    static let pickCover: CGFloat = 80             // token-lint: allow drawn playlist row
    static let menuEnter: CGFloat = 0.96
    /// **The player comes out of the pill**: the cover first, the rest once it is nearly there. The other way round the rest goes
    /// at once and the pages show under the cover on its way back.
    static let contentAfter = 0.2                  // token-lint: allow a waiting time, not a length
    /// The same with lyrics or queue beside it.
    static let besideAfter = 0.16                  // token-lint: allow a waiting time, not a length
    /// How long the player is still drawn after it closed: the cover's way (`backdrop`), settled.
    static let doorCloses: Duration = .milliseconds(620)
    /// How far what comes beside the cover travels while it fades in.
    static let besideTravel: CGFloat = 36          // token-lint: allow a short way
    /// Start waits this long for the server when only a few own cards are known, and for the first covers.
    static let startWaits: Duration = .seconds(3)
    static let startCovers = 0.6                   // token-lint: allow a waiting time
    static let songGrow: CGFloat = 1.05            // token-lint: allow title and artist in focus
    /// The least a coming page shows, so it can take the focus at once.
    static let firstLight = 0.02
    /// Play and pause passing over into each other, as in the player on the other devices.
    static let glyphSwap: CGFloat = 0.6

    // Lyrics on their way, failed or without times
    static let lyricsPlain = 0.92
    static let lyricsBarHeight: CGFloat = 44       // token-lint: allow drawn placeholder
    static let lyricsBarCorner: CGFloat = 14       // token-lint: allow drawn placeholder
    static let lyricsBarPitch: CGFloat = 86        // token-lint: allow drawn placeholder
    static let lyricsBarPause: CGFloat = 32        // token-lint: allow drawn gap between verses
    static let lyricsBarTop: CGFloat = 84         // token-lint: allow drawn placeholder
    /// Shares of the width; 0 is the gap between two verses.
    static let lyricsBars: [CGFloat] = [0.6, 0.72, 0, 0.52, 0.76, 0, 0.66, 0.46, 0, 0.58]
    static let lyricsBarFill = 0.14
    static let lyricsBarFade = 0.07
    /// The short notice over the player: above the sleeve.
    static let playerNoticeTop: CGFloat = 20
    /// Under the top bar, above the chips and the title of Start, Bibliothek and Suche.
    static let placeNoticeTop: CGFloat = 78        // token-lint: allow free strip under the bar
    /// Over a page without a bar: beside the pill of the running song, above cover and first row (up into the safe margin).
    static let pageNoticeTop: CGFloat = -34        // token-lint: allow free strip above the first row

    // Pages on their way, two CDs, an empty list.
    static let barCorner: CGFloat = 8   // token-lint: allow drawn placeholder
    static let startTitleBar = CGSize(width: 460, height: 52)   // token-lint: allow drawn placeholder
    static let startTitleTop: CGFloat = 232   // token-lint: allow drawn placeholder
    static let startMetaBar = CGSize(width: 260, height: 26)   // token-lint: allow drawn placeholder
    static let startMetaTop: CGFloat = 312   // token-lint: allow drawn placeholder
    static let startHeadingBar = CGSize(width: 240, height: 32)   // token-lint: allow drawn placeholder
    static let startHeadingTop: CGFloat = 550   // token-lint: allow drawn placeholder
    static let recordTitleBar = CGSize(width: 380, height: 42)   // token-lint: allow drawn placeholder
    static let recordTitleTop: CGFloat = 598   // token-lint: allow drawn placeholder
    static let recordArtistBar = CGSize(width: 220, height: 28)   // token-lint: allow drawn placeholder
    static let recordArtistTop: CGFloat = 660   // token-lint: allow drawn placeholder
    static let recordFactsBar = CGSize(width: 320, height: 20)   // token-lint: allow drawn placeholder
    static let recordFactsTop: CGFloat = 704   // token-lint: allow drawn placeholder
    static let songBarNumber: CGFloat = 24   // token-lint: allow drawn placeholder
    static let songBarTime = CGSize(width: 60, height: 20)   // token-lint: allow drawn placeholder
    static let songBars: [CGFloat] = [260, 380, 210, 320]   // token-lint: allow drawn placeholder
    static let songBarCount = 8
    static let discTop: CGFloat = 148              // token-lint: allow drawn "CD 1"
    static let discHeight: CGFloat = 56            // token-lint: allow drawn "CD 1"
    static let discGap: CGFloat = 24               // token-lint: allow drawn room above "CD 2"
    static let idleButton = 0.35


    // Missing music and requests.
    static let requestTop: CGFloat = 196   // token-lint: allow drawn
    static let requestLeading: CGFloat = 160   // token-lint: allow drawn
    static let requestTitleTop: CGFloat = 100   // token-lint: allow drawn
    static let requestWidth: CGFloat = 1600   // token-lint: allow drawn
    static let requestRow: CGFloat = 134   // token-lint: allow drawn
    static let requestGap: CGFloat = 12   // token-lint: allow drawn
    static let requestCorner: CGFloat = SwiftlyTVLook.row   // token-lint: allow drawn
    static let requestCover: CGFloat = 100   // token-lint: allow drawn
    static let requestCoverCorner: CGFloat = SwiftlyTVLook.rowCover   // token-lint: allow drawn
    static let requestInset: CGFloat = 17   // token-lint: allow drawn
    static let requestWords: CGFloat = 25   // token-lint: allow drawn
    static let requestState: CGFloat = 900   // token-lint: allow drawn
    static let requestDot: CGFloat = 12   // token-lint: allow drawn
    static let requestDotGap: CGFloat = 16   // token-lint: allow drawn
    static let requestTrailing: CGFloat = 28   // token-lint: allow drawn
    static let arrivalWidth: CGFloat = 600   // token-lint: allow drawn
    static let arrivalHeight: CGFloat = 116   // token-lint: allow drawn
    static let arrivalCorner: CGFloat = SwiftlyTVLook.card   // token-lint: allow drawn
    static let arrivalCover: CGFloat = 84   // token-lint: allow drawn
    static let arrivalInset: CGFloat = 16   // token-lint: allow drawn
    static let arrivalWords: CGFloat = 22   // token-lint: allow drawn
    static let arrivalBottom: CGFloat = 64   // token-lint: allow drawn
    static let arrivalStays: Duration = .seconds(6)   // token-lint: allow a waiting time

    static let noWordsTop: CGFloat = 400           // token-lint: allow drawn "Text nicht geladen"
    static let noWordsButton: CGFloat = 340        // token-lint: allow drawn "Erneut versuchen"
    static let noQueueTop: CGFloat = 400           // token-lint: allow drawn "Danach kommt nichts mehr"
    /// A placeholder comes after this long, and once there it stays at least that long.
    static let placeholderAfter: Duration = .milliseconds(300)   // token-lint: allow a waiting time
    static let placeholderAtLeast: Duration = .milliseconds(500) // token-lint: allow a waiting time

    // Shades and quiet text on the cover's ground
    static let albumShade = 0.34
    static let playerShade = 0.2
    static let onGroundQuiet = 0.7
    static let onGroundLight = 0.8
    static let numberQuiet = 0.6
    static let noCoverTop = Color(red: 0x2A / 255, green: 0x2A / 255, blue: 0x2E / 255)   // token-lint: allow drawn ground of an album without a cover

    /// The bars that stand for a missing cover, as a share of its side.
    static let noCoverGlyph: CGFloat = 0.3
    static let pickDelay: Duration = .milliseconds(250)   // token-lint: allow the Player's TV start waits as long before the picture changes
}

/// The type of these pages, all of it through the app's typeface.
enum MusicTVType {
    static let sleeveTitle = Font.app(size: 56, weight: .bold)       // token-lint: allow drawn album title
    static let sleeveArtist = Font.app(size: 30, weight: .semibold)                    // token-lint: allow drawn artist line
    static let requestTitle = Font.app(size: 34, weight: .semibold)  // token-lint: allow drawn row of "Anfragen"
    static let requestAction = Font.app(size: 26, weight: .semibold) // token-lint: allow drawn word at its end
    static let arrivalTitle = Font.app(size: 30, weight: .semibold)  // token-lint: allow drawn "Falter ist da"
    static let disc = Font.app(size: 30, weight: .semibold)          // token-lint: allow drawn "CD 1"
    static let meta = Font.app(size: 26)                             // token-lint: allow drawn facts line
    static let time = Font.app(size: 26)                             // token-lint: allow drawn times
    static let rowTitle = Font.app(size: 31, weight: .medium)        // token-lint: allow drawn song title
    static let rowNumber = Font.app(size: 28)                        // token-lint: allow drawn track number
    static let rowSecond = Font.app(size: 24)                        // token-lint: allow drawn guests line
    static let queueSecond = Font.app(size: 25)                      // token-lint: allow drawn queue artist
    static let coverRowTitle = Font.app(size: 29, weight: .medium)   // token-lint: allow drawn song title beside a cover
    static let pageTitle = Font.app(size: 48, weight: .bold)         // token-lint: allow drawn title of a list page
    static let blockTitle = Font.app(size: 34, weight: .semibold)    // token-lint: allow drawn heading over rows and tiles
    static let genre = Font.app(size: 32, weight: .semibold)         // token-lint: allow drawn genre name
    static let queueHeading = Font.app(size: 34, weight: .semibold)  // token-lint: allow drawn queue heading
    static let pillTitle = Font.app(size: 26, weight: .semibold)     // token-lint: allow drawn now playing pill
    static let word = Font.app(size: 24)                             // token-lint: allow drawn word under a small button
    static let cardTitle = Font.app(size: 29, weight: .semibold)     // token-lint: allow drawn card of "Weiterhören"
    static let playerTitle = Font.app(size: 38, weight: .bold)       // token-lint: allow drawn song at the bottom left
    static let playerArtist = Font.app(size: 28)                     // token-lint: allow drawn song at the bottom left
    static let panelTitle = Font.app(size: 40, weight: .bold)        // token-lint: allow drawn song in "Läuft auf"
    static let pickTitle = Font.app(size: 38, weight: .bold)         // token-lint: allow drawn heading of a panel
    static let pickRowTitle = Font.app(size: 32, weight: .semibold)  // token-lint: allow drawn playlist name
    static let menuTitle = Font.app(size: 29, weight: .medium)       // token-lint: allow drawn menu row
    static let menuValue = Font.app(size: 24)                        // token-lint: allow drawn value of a menu row
    static let notice = Font.app(size: 36, weight: .semibold)        // token-lint: allow drawn line in an empty half of the player
    static func lyrics(_ size: CGFloat) -> Font { .app(size: size, weight: .bold) }
}
