package de.paulherter.swiftly.music.tv

import androidx.compose.runtime.Composable
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.unit.dp
import de.paulherter.swiftly.design.SwiftlyTokens
import de.paulherter.swiftly.design.SwiftlyType
import de.paulherter.swiftly.design.TypeWeight
import de.paulherter.swiftly.design.parts.SwiftlyTvLook

/**
 * The measures of the TV pages, the numbers of `MusicTVSpec.swift`. The root sets the density so that the screen is 1920 dp wide
 * ([TvActivity]): one dp here is one point there.
 */
internal object TvSpec {
    val screenWidth = 1920.dp
    val screenHeight = 1080.dp
    val edge = SwiftlyTokens.TV.Spacing.page.dp

    // The bar on top
    val barTop = 60.dp
    val barHeight = 72.dp
    val tabHeight = 62.dp
    val glyph = 30.dp
    val avatar = 72.dp

    // Grids: six tiles from edge to edge, the gap is what is left between them
    val contentWidth = 1760.dp
    const val gridColumns = 6
    val gridGap = (contentWidth - tile.dp * gridColumns) / (gridColumns - 1)
    val gridPitch = 386.dp
    val artistPitch = 340.dp
    val gridTop = 324.dp
    val plainGridTop = 240.dp
    /** The filters of Bibliothek and Suche. */
    val filterTop = 196.dp
    val songsTop = 310.dp
    val capsuleArrow = 18.dp
    const val glowValue = 0.28f
    val headTop = 80.dp
    val headMetaTop = 146.dp
    val headButtonTop = 200.dp
    val headWidth = 1272.dp

    // Song rows with a cover
    val coverRow = 88.dp
    val coverRowCover = 64.dp
    val coverRowInset = 12.dp
    val coverRowPitch = 106.dp
    val coverRowPitchWide = 106.dp
    val coverRowNumberWide = 92.dp

    // Genre tiles
    const val genreColumns = 3
    val genreHeight = 140.dp
    val genreGlyph = 116.dp
    /** The sign of a genre without a cover, inside the cover's box. */
    val genreSign = 72.dp
    const val genreSignRest = 0.3f
    val genreGap = 30.dp
    val genreInset = 32.dp

    // Menus and panels
    val menuRow = 76.dp
    val menuWidth = 560.dp
    val menuInset = 24.dp
    val menuGlyph = 36.dp
    val menuGlyphSlot = 36.dp
    /** A row with a second line, and the quiet title over the rows. */
    val menuRowTwo = 92.dp
    val menuTitle = 54.dp
    /** "Mehr" of an album: beside its button, so cover and title stay free. */
    val menuRecordLeft = 604.dp
    val menuRecordBottom = 978.dp
    /** Over the player's time bar. */
    val menuPlayerBottom = 818.dp
    val panelCover = 140.dp
    val panelCoverCorner = 32.dp
    val panelSafeButton = 254.dp
    val menuPad = 12.dp
    val menuMax = 840.dp
    val menuCorner = SwiftlyTvLook.card.dp
    val panelCorner = SwiftlyTvLook.card.dp
    const val menuEnter = 0.96f

    val panelWidth = 800.dp
    val panelInset = 48.dp
    /** The panel that asks for a name: the keys at the left, its two buttons beside them. */
    val nameWidth = 900.dp

    // The list of playlists
    val pickHeight = 860.dp
    val pickHead = 110.dp
    val pickRow = 108.dp
    val pickRowGap = 4.dp
    val pickInset = 24.dp
    val pickCover = 80.dp
    const val pickShapes = 6

    // The search
    val keyboardWidth = 460.dp
    val keyboardInset = 16.dp
    val keysWidth = keyboardWidth - keyboardInset * 2
    const val keyColumns = 6
    val keySide = 64.dp
    /** Six keys from edge to edge. */
    val keyGap = (keysWidth - keySide * keyColumns) / (keyColumns - 1)
    val keyRowGap = 8.dp
    val fieldGap = 16.dp
    val fieldHeight = 72.dp
    val fieldInset = 24.dp
    val caretWidth = 3.dp
    val caretHeight = 34.dp
    val hitsLeft = 620.dp
    val hitsTop = 296.dp
    val hitsWidth = screenWidth - edge - hitsLeft
    /** The room a focused tile needs left of the drawn edge. */
    val hitsGrowth = 30.dp
    const val hitsColumns = 4
    val hitsBlock = 448.dp
    val topHitWidth = 312.dp
    const val topHitSongs = 3
    val hitsSongsLead = 12.dp
    val hitsSongPitch = 100.dp
    val recentsTitle = 72.dp
    val recentsRow = 116.dp

    // What the library lacks
    val markDot = 12.dp
    val markInset = 14.dp
    val requestLeft = 160.dp
    val requestTitleTop = 100.dp
    val requestTop = 196.dp
    /** With the two capsules over it. */
    val requestTopUnder = 280.dp
    val requestCapsules = 186.dp
    val requestWidth = 1600.dp
    val requestRow = 134.dp
    val requestGap = 12.dp
    val requestCorner = SwiftlyTvLook.row.dp
    val requestCover = 100.dp
    val requestCoverCorner = SwiftlyTvLook.rowCover.dp
    val requestInset = 17.dp
    val requestWords = 25.dp
    val requestState = 900.dp
    val requestDotGap = 16.dp
    val requestTrailing = 28.dp
    const val requestShapes = 5
    const val busy = 0.5f
    val arrivalWidth = 600.dp
    val arrivalHeight = 116.dp
    val arrivalCorner = SwiftlyTvLook.card.dp
    val arrivalCover = 84.dp
    val arrivalInset = 16.dp
    val arrivalWords = 22.dp
    val arrivalBottom = 64.dp
    const val ARRIVAL_MS = 6_000L

    // Tiles and rows
    const val tile = 252f
    val tileGap = 52.dp
    val railPitch = 483.dp
    val railHeading = 12.dp
    val railPictures = 91.dp
    val rowsTop = 534.dp

    // Start
    /** The cover in a row of Start, wider than in the grids; tiles every 300. */
    const val startTile = 260f
    val startTileGap = 40.dp
    // "Weiterhören": cards, three in a row and two rows, one block of its own height
    const val cards = 6
    const val cardColumns = 3
    val cardWidth = 572.dp
    val cardHeight = 128.dp
    val cardGap = 22.dp
    val cardRowGap = 24.dp
    val cardCover = 100.dp
    val cardInset = 14.dp
    val cardWords = 24.dp
    val cardTrailing = 28.dp
    /** From "Weiterhören" to the next heading. */
    val cardsBlock = 392.dp
    const val cardLineFocused = 0.66f
    /** Start waits this long for the server when only a few own cards are known, and for the first covers. */
    const val START_WAITS_MS = 3_000L
    const val START_COVERS_MS = 600L
    val titleTop = 220.dp
    val titleSlot = 68.dp
    val wordsWidth = 1040.dp
    val metaTop = 304.dp
    val heroCover = 400.dp
    val heroCoverTop = 164.dp
    val heroCoverLeft = 1440.dp
    val washWidth = 1180.dp
    val washHeight = 700.dp
    const val toneValue = 0.13f
    const val PICK_MS = 250L

    // The sleeve of album and player
    val sleeve = 500.dp
    val sleeveTop = 60.dp
    val sleeveBlock = 592.dp
    val sleeveCorner = SwiftlyTvLook.sleeve.dp
    val sleeveToTitle = 26.dp
    val overTitle = 40.dp
    /** The heart on the sleeve of Lieblingssongs, larger than on a tile. */
    const val sleeveHeart = 0.43f
    /** A button that has nothing to do and only holds the focus. */
    const val idleButton = 0.35f
    val artistTop = 654.dp
    val metaLineTop = 696.dp
    val playButton = 300.dp
    /** "Abspielen" is as wide as the cover and stands under it, the small buttons with their words below. */
    val playTop = 760.dp
    val playHeight = 88.dp
    val wordTop = 868.dp
    val wordHeight = 108.dp
    val wordWidth = 166.dp
    val wordGlyph = 38.dp
    val lowHeight = 66.dp
    val buttonGap = 14.dp
    val button = SwiftlyTokens.TV.Size.primaryHeight.dp

    // The column beside it
    val columnLeft = 700.dp
    val columnWidth = 1140.dp
    val columnInset = 32.dp
    val songTop = 172.dp
    val songRow = 88.dp
    val songNumber = 66.dp
    /** From one song to the next: the row and the gap under it. */
    val songPitch = 106.dp
    /** Headings and tiles beside a sleeve begin with the cover of a song row, not with its surface. */
    val columnHead = 12.dp
    val artistShelfTop = 160.dp
    /** The distance of the Top-Songs. */
    val artistSongPitch = 100.dp
    val listFadeTop = 24.dp
    val discHeight = 56.dp
    val discGap = 24.dp
    val railGap = 49.6.dp
    val railBlock = 458.dp
    val railTitle = 72.dp
    val railGrowth = 20.dp
    val topSongsTitle = 64.dp
    val topSongsAfter = 36.dp
    const val topSongs = 4

    // The pill of the song that plays
    val pillCoverCorner = 9.dp
    val pillTrailing = 26.dp
    /** A long title runs out here, clear of the tabs. */
    val pillMost = 520.dp
    val pillHeight = 72.dp
    val pillCover = 46.dp
    val pillInset = 18.dp
    val pillGap = 16.dp

    // The player: the cover in the middle, or at the left with the lyrics or the queue beside it
    val cover = 700.dp
    val coverTop = 84.dp
    val coverBeside = 620.dp
    val coverBesideTop = 124.dp
    val besideLeft = 820.dp
    val besideWidth = 1020.dp
    val queueLeft = 808.dp
    val queueWidth = 1032.dp
    val timeBarWidth = 1520.dp
    val songNameTop = 918.dp
    val songNameWidth = 488.dp
    val songNameToPlus = 24.dp
    const val songGrow = 1.05f
    /** The free glyphs: their middle line, the field each has for the focus, and the sizes at rest. What counts is the one the remote is on, [signFocus] larger (52, 34, 28, 30). */
    val signMiddle = 962.dp
    val signBox = 80.dp
    val signPlus = 25.dp
    val signMode = 23.dp
    val signSkip = 28.dp
    val signPlay = 42.dp
    val signModeOff = 184.dp
    val signSkipOff = 98.dp
    const val signFocus = 1.22f
    const val signBeside = 0.55f
    const val signModeRest = 0.8f
    /** The glass group at the right: three signs. */
    val groupHeight = 64.dp
    val groupStep = 70.dp
    val groupTop = 930.dp
    val groupGlyph = 25.dp
    /** The cover comes out of the pill first, the rest once it is nearly there. */
    const val CONTENT_AFTER_MS = 200L
    const val BESIDE_AFTER_MS = 160L
    /** How far what comes beside the cover travels while it fades in. */
    val besideTravel = 36.dp
    val barLineTop = 860.dp
    val barField = 60.dp
    const val REST_MS = 8_000L
    val lyricsLeft = 820.dp
    val lyricsTop = 56.dp
    const val lyricsSize = 56f
    const val lyricsSizeRest = 62f
    val lyricsBottom = 812.dp
    val lyricsBottomRest = 900.dp
    val lyricsWidth = 1040.dp
    const val lyricsAnchor = 0.4f
    const val lyricsSung = 0.5f
    const val lyricsComing = 0.62f
    const val lyricsPlain = 0.92f
    const val plainFade = 0.3f
    val lyricsBarTop = 84.dp
    val lyricsBarHeight = 44.dp
    val lyricsBarPitch = 86.dp
    val lyricsBarPause = 32.dp
    const val lyricsBarCorner = 14f
    /** Shares of the width; 0 is the gap between two verses. */
    val lyricsBars = listOf(0.6f, 0.72f, 0f, 0.52f, 0.76f, 0f, 0.66f, 0.46f, 0f, 0.58f)
    val queueTop = 72.dp
    val queueRowsTop = 140.dp
    val queueRow = 88.dp
    val queueGap = 12.dp
    val queueCover = 64.dp
    val queueBottom = 812.dp
    val queueFade = 122.dp
    val noWordsTop = 400.dp
    val noWordsButton = 340.dp
    val noQueueTop = 400.dp

    /** A placeholder comes after this long, and once there it stays at least that long. */
    const val PLACEHOLDER_AFTER_MS = 300L
    const val PLACEHOLDER_LEAST_MS = 500L
    const val placeholderCorner = 8f
    const val songBars = 8

    // Shades and quiet text on a cover's ground
    const val albumShade = 0.34f
    const val playerShade = 0.2f
    const val quiet = 0.7f
    const val light = 0.8f
    const val numberQuiet = 0.6f
    const val on = 0.24f
    val noCoverTop = Color(0xFF2A2A2E)

    const val focusScale = 1f
    const val keyFocus = 1.1f
    const val avatarScale = 1.1f
    /** The veil over a small profile picture at rest; it opens under the focus. */
    const val avatarRest = 0.22f
    /** A tile's picture grows, and its words make room for it. */
    const val tileScale = 1.1f
    val tileCaptionDrop = 14.dp
    val tileRim = 1.5.dp
    const val tileRimTop = 0.08f
    const val tileRimBottom = 0.02f
    const val pressedScale = 0.97f
    const val glyphSwap = 0.6f
    /** How long a short notice stands. */
    const val NOTICE_MS = 6_000L
    /** Under the bar of the three places; on a page without a bar above its first row. */
    val placeNoticeTop = 138.dp
    val pageNoticeTop = 26.dp
}

internal val White = SwiftlyTokens.Colors.textOnGlass.color
/** The surface under the focus: a calmer white, and it does not grow. */
internal val FocusWhite = White.copy(alpha = 0.88f)

/** The type of the TV pages (`MusicTVType`). */
internal object TvType {
    val hero: TextStyle @Composable get() = type(56f, TypeWeight.Bold)
    val sleeveTitle: TextStyle @Composable get() = type(56f, TypeWeight.Bold)
    val sleeveArtist: TextStyle @Composable get() = type(30f, TypeWeight.Semibold)
    val railTitle: TextStyle @Composable get() = type(40f, TypeWeight.Semibold)
    val tab: TextStyle @Composable get() = type(SwiftlyTvLook.tabLabel, TypeWeight.Semibold)
    val play: TextStyle @Composable get() = type(34f, TypeWeight.Semibold)
    val disc: TextStyle @Composable get() = type(30f, TypeWeight.Semibold)
    val meta: TextStyle @Composable get() = type(26f)
    val time: TextStyle @Composable get() = type(26f)
    val rowTitle: TextStyle @Composable get() = type(31f, TypeWeight.Medium)
    val rowNumber: TextStyle @Composable get() = type(28f)
    val rowSecond: TextStyle @Composable get() = type(24f)
    val queueSecond: TextStyle @Composable get() = type(25f)
    val blockTitle: TextStyle @Composable get() = type(34f, TypeWeight.Semibold)
    val coverRowTitle: TextStyle @Composable get() = type(29f, TypeWeight.Medium)
    val pageTitle: TextStyle @Composable get() = type(48f, TypeWeight.Bold)
    val genre: TextStyle @Composable get() = type(32f, TypeWeight.Semibold)
    val capsule: TextStyle @Composable get() = type(26f, TypeWeight.Semibold)
    val panelTitle: TextStyle @Composable get() = type(40f, TypeWeight.Bold)
    val pickTitle: TextStyle @Composable get() = type(38f, TypeWeight.Bold)
    val field: TextStyle @Composable get() = type(28f)
    val key: TextStyle @Composable get() = type(30f, TypeWeight.Semibold)
    val pickRow: TextStyle @Composable get() = type(32f, TypeWeight.Semibold)
    val requestTitle: TextStyle @Composable get() = type(34f, TypeWeight.Semibold)
    val menuTitle: TextStyle @Composable get() = type(29f, TypeWeight.Medium)
    val menuValue: TextStyle @Composable get() = type(24f)
    val pillTitle: TextStyle @Composable get() = type(26f, TypeWeight.Semibold)
    val statusTitle: TextStyle @Composable get() = type(40f, TypeWeight.Bold)
    /** The word under a small button. */
    val word: TextStyle @Composable get() = type(24f)
    /** A card of "Weiterhören". */
    val cardTitle: TextStyle @Composable get() = type(29f, TypeWeight.Semibold)
    /** The song at the bottom left of the player. */
    val playerTitle: TextStyle @Composable get() = type(38f, TypeWeight.Bold)
    val playerArtist: TextStyle @Composable get() = type(28f)
    val notice: TextStyle @Composable get() = type(36f, TypeWeight.Semibold)

    @Composable
    fun lyrics(size: Float): TextStyle = type(size, TypeWeight.Bold)

    @Composable
    private fun type(size: Float, weight: TypeWeight = TypeWeight.Regular): TextStyle = SwiftlyType.plain(size, weight).copy(color = White)
}

/** Digits of one width, so running times and numbers stand still. */
internal fun TextStyle.digits(): TextStyle = copy(fontFeatureSettings = "tnum")
