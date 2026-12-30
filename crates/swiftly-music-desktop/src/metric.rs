//! The measures of the Mac version (`Sources/Music/Wide/WideMetric.swift`), in layout points: the whole window is drawn at
//! 0.88 of them, as on the Mac.

use swiftly_design::tokens_generated::touch;

/// Layout points of a measure that is given on the screen.
pub(crate) const fn screen(v: f32) -> f32 {
    v / swiftly_desktop::desk::BASE_FACTOR
}

/// The first size of the window, in window points (`MusicMacApp`).
pub const WINDOW: (f64, f64) = (1280.0, 800.0);
/// The smallest window, as on the Mac: narrower than the player's, so the column over the page and the short bar are in reach.
pub const WINDOW_MIN: (f64, f64) = (790.0, 540.0);
/// One margin everywhere: to every edge of the window, and between top row, column and player.
pub const EDGE: f32 = touch::SPACE_LG;
/// A page's own margin: wider than the window's.
pub const MARGIN: f32 = touch::SPACE_PAGE_WIDE;
/// The corners, in three steps: a picture, a row or control, a surface.
pub const CORNER_SMALL: f32 = swiftly_ui::corner::SMALL;
/// See [`CORNER_SMALL`].
pub const CORNER: f32 = swiftly_ui::corner::CONTROL;
/// See [`CORNER_SMALL`].
pub const CORNER_AREA: f32 = swiftly_ui::corner::AREA;
/// The sidebar with the library.
pub const SIDEBAR: f32 = 292.0;
/// Its first row, on the line of the search row. The caption strip lies over both, so nothing has to clear window buttons.
pub const SIDEBAR_FIRST: f32 = EDGE + (ROW_HEIGHT - touch::SIZE_CONTROL_HEIGHT) / 2.0;
/// A row of the sidebar's library, and its cover.
pub const LIBRARY_ROW: f32 = 56.0;
/// See [`LIBRARY_ROW`].
pub const LIBRARY_COVER: f32 = touch::SIZE_CONTROL_HEIGHT;
/// The search row: from the top edge, its height, and to the page.
pub const ROW_TOP: f32 = EDGE;
/// Height of the search field.
pub const ROW_HEIGHT: f32 = 48.0;
/// Search row to the page.
pub const ROW_BOTTOM: f32 = EDGE;
/// Where a page begins.
pub const TOP_ROOM: f32 = ROW_TOP + ROW_HEIGHT + ROW_BOTTOM;
/// The content of a page begins this much higher: the Mac takes the window's safe area, which its scale does not shrink, off
/// [`TOP_ROOM`].
pub const PAGE_TOP: f32 = TOP_ROOM - 4.5;
/// Start's tiles under the page's top.
pub const START_TOP: f32 = 11.5;
/// Run-out under the search field.
pub const TOP_FADE: f32 = 118.0;
/// Run-out behind the player.
pub const BOTTOM_FADE: f32 = 132.0;
/// A tile of a rail.
pub const TILE: f32 = 172.0;
/// Room of the two lines under a tile, and of the one name under a round picture.
pub const CAPTIONS: f32 = 42.0;
/// See [`CAPTIONS`].
pub const CAPTION: f32 = 25.0;
/// The first line under a tile to the second.
pub const CAPTION_GAP: f32 = 3.5;
/// The play mark on a tile, and how far it stands from the cover's edges.
pub const PLAY_MARK: f32 = 42.0;
/// See [`PLAY_MARK`].
pub const PLAY_INSET: f32 = 10.0;
/// A song row of an album (`PageMetric.trackRow`).
pub const TRACK_ROW: f32 = 52.0;
/// White button to the row of actions.
pub const BUTTON_TO_ROW: f32 = touch::SPACE_MD;
/// Height of the row of actions.
pub const ACTIONS: f32 = 52.0;
/// Songs to "Mehr von".
pub const MORE_TOP: f32 = 30.0;
/// The title of a list page under the page's top, and the lines of its head.
pub const TITLE_RISE: f32 = 3.0;
/// Title to the next line.
pub const TITLE_ROW: f32 = 46.0;
/// The line of the facts.
pub const COUNT_ROW: f32 = touch::SPACE_XL;
/// Chips to the content.
pub const TOOL_ROW: f32 = 52.0;
/// A chip or a round button beside it.
pub const TOOL: f32 = touch::SIZE_CHIP_HEIGHT;
/// The glyph of the round button.
pub const TOOL_GLYPH: f32 = 17.0;
/// Rows of a grid.
pub const GRID_ROW: f32 = touch::SPACE_LG;
/// A song with its cover.
pub const SONG_ROW: f32 = 56.0;
/// See [`SONG_ROW`].
pub const SONG_COVER: f32 = touch::SIZE_CONTROL_HEIGHT;
/// From this width on a song names its album.
pub const ALBUM_COLUMN_FROM: f32 = 720.0;
/// Search row to the head of an album, a playlist, an artist.
pub const HEAD_TOP: f32 = touch::SPACE_XL;
/// Picture to words, head to songs.
pub const HEAD_GAP: f32 = touch::SPACE_GRID_ROW;
/// Head to the songs of an album or a list.
pub const HEAD_TO_SONGS: f32 = 2.0 * HEAD_GAP;
/// The name beside a picture that stands over the songs.
pub const HEAD_TITLE: f32 = 30.0;
/// A band of the equalizer in the settings: its width and the height of its track.
pub const BAND: f32 = 30.0;
/// See [`BAND`].
pub const BAND_TRACK: f32 = 126.0;
/// A look to pick: its tile, the frame around the one that is worn, and the gap to the next look.
pub const LOOK: (f32, f32, f32) = (60.0, 68.0, 6.0);
/// A dot of the accent colours, and the ring around the chosen one.
pub const ACCENT_DOT: (f32, f32) = (22.0, 30.0);
/// A row of the table with the user's own headers.
pub const TABLE_ROW: f32 = 32.0;
/// A line under "Was ist neu": the column of its glyph, and its height.
pub const NEWS_GLYPH: f32 = 26.0;
/// See [`NEWS_GLYPH`].
pub const NEWS_ROW: f32 = 42.0;
/// The window for one of the user's own headers.
pub const HEADER_WINDOW: f32 = 400.0;
/// A genre as a wide low card: its least width and its height.
pub const GENRE: (f32, f32) = (230.0, 72.0);
/// The window that asks for a name: width, height, corner.
pub const NAME_WINDOW: (f32, f32) = (400.0, 224.0);
/// The width of a question with two answers.
pub const ASK_WINDOW: f32 = 320.0;
/// "Zu Playlist hinzufügen".
pub const PICKER: (f32, f32) = (420.0, 560.0);
/// A row of it.
pub const PICKER_ROW: f32 = 60.0;
/// The corner of every small window.
pub const WINDOW_CORNER: f32 = 28.0;
/// The player bar.
pub const BAR: f32 = 72.0;
/// The player as a capsule, its height and its widest.
pub const CAPSULE: f32 = 48.0;
/// See [`CAPSULE`].
pub const CAPSULE_MOST: f32 = 420.0;
/// Air over the player.
pub const CLEARANCE: f32 = touch::SPACE_XL;
/// Rail to rail.
pub const RAIL_GAP: f32 = 36.0;
/// Rail title to its tiles.
pub const TITLE_TO_TILES: f32 = 10.0;
/// The line of a rail title.
pub const RAIL_TITLE: f32 = 28.0;

/// The menu of a song, a page, the player.
pub const MENU: f32 = 300.0;
/// The list of the devices.
pub const DEVICES: f32 = 320.0;
/// How much of the accent lies under the name of the device that plays.
pub const DEVICE_WASH: f32 = 0.16;

/// The column on the right: song, lyrics or queue. It stands free under the top row, over the player.
pub const COLUMN: f32 = 352.0;
/// What the page gives it: the column, its margin, and a little air for the rails that run out beside it.
pub const COLUMN_ROOM: f32 = COLUMN + EDGE + touch::SPACE_SM;

/// The number in front of a song: "1000" needs more room.
pub fn number_column(count: usize) -> f32 {
    if count >= 1000 { 58.0 } else { 52.0 }
}

/// Tiles from `least` on that fill `width`: how many stand in a row, and how wide each is.
pub fn columns(width: f32, least: f32) -> (usize, f32) {
    let gap = touch::SPACE_TILE_GAP;
    let count = ((width + gap) / (least + gap)).floor().max(1.0);
    (
        count as usize,
        ((width - gap * (count - 1.0)) / count).max(0.0),
    )
}

/// The picture over the songs: never lower than name and buttons beside it.
pub fn head_side(page: f32) -> f32 {
    (page * 0.3).clamp(200.0, 232.0)
}

/// The tile of a rail inside a column `width` wide.
pub fn rail_tile(width: f32) -> f32 {
    if width <= 0.0 || width >= 760.0 {
        return TILE;
    }
    let count = if width < 620.0 { 3.0 } else { 4.0 };
    ((width - (count - 1.0) * touch::SPACE_TILE_GAP) / count)
        .floor()
        .max(0.0)
}

/// What the player bar leaves out as it gets narrower; everything left out stands in its "…" menu.
///
/// The volume never goes: first shuffle and repeat make room, then the slider becomes the loudspeaker with a slider over
/// it, and the heart goes last (`WideBarRules`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BarRules {
    /// Shuffle and repeat.
    pub extras: bool,
    /// The name of another device.
    pub named: bool,
    /// The slider stands in the bar; else the loudspeaker brings it up under the pointer.
    pub slider: bool,
    /// The heart.
    pub heart: bool,
    /// Only a capsule fits.
    pub capsule: bool,
}

impl BarRules {
    /// The rules for a bar that is `width` points wide on the screen.
    pub fn of(width: f32) -> Self {
        Self {
            extras: width >= 880.0,
            named: width >= 880.0,
            slider: width >= 860.0,
            heart: width >= 680.0,
            capsule: width < 600.0,
        }
    }
}

/// How the window is divided.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Layout {
    /// The window.
    pub width: f32,
    /// See [`Layout::width`].
    pub height: f32,
    /// The page beside the sidebar and the column.
    pub page: f32,
    /// The player bar: it lies under the whole window, sidebar and column included.
    pub bar_width: f32,
    /// What fits into it.
    pub bar: BarRules,
    /// The sidebar is not beside the page: a button of the top row lays it over the page.
    pub folded: bool,
    /// The column on the right stands beside the page.
    pub column_beside: bool,
}

impl Layout {
    /// The division of a window of `width` by `height` layout points, with a song for the column on the right or not.
    pub fn of(width: f32, height: f32, song: bool) -> Self {
        let seen = width * swiftly_desktop::desk::BASE_FACTOR;
        let folded = seen < 760.0;
        let column_beside = song && seen >= 1040.0;
        let left = if folded { 0.0 } else { SIDEBAR };
        let right = if column_beside { COLUMN_ROOM } else { 0.0 };
        let page = (width - left - right).max(0.0);
        let room = (width - 2.0 * EDGE).max(0.0);
        let bar = BarRules::of(room * swiftly_desktop::desk::BASE_FACTOR);
        Self {
            width,
            height,
            page,
            bar_width: if bar.capsule {
                room.min(CAPSULE_MOST)
            } else {
                room
            },
            bar,
            folded,
            column_beside,
        }
    }

    /// Where the page begins.
    pub fn left(&self) -> f32 {
        if self.folded { 0.0 } else { SIDEBAR }
    }

    /// The page without its edges.
    pub fn inner(&self) -> f32 {
        (self.page - 2.0 * MARGIN).max(0.0)
    }

    /// The page with the ground that runs on behind the column.
    pub fn ground(&self) -> f32 {
        (self.width - self.left()).max(0.0)
    }

    /// What the player takes at the window's lower edge, its margin included.
    pub fn bar_room(&self) -> f32 {
        EDGE + if self.bar.capsule { CAPSULE } else { BAR }
    }

    /// What a page keeps free at its end.
    pub fn clearance(&self, player: bool) -> f32 {
        CLEARANCE + if player { self.bar_room() } else { 0.0 }
    }

    /// The column: its upper edge and its height.
    pub fn column(&self) -> (f32, f32) {
        let height = self.height - TOP_ROOM - self.bar_room() - EDGE;
        (TOP_ROOM, height.max(0.0))
    }
}
