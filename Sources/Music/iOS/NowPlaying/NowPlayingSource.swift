import SwiftUI
import SwiftlyMusicCore
import SwiftlyDesign

/// What the cover shows. Equality includes the picture: a view holding a `SongCover` must redraw when the picture arrives
/// (06.12.: equal by id alone, the big cover stayed black after a song change).
struct SongCover: Equatable {
    let id: String
    let image: UIImage?
    /// The picture is on its way: the place stays empty, without the glyph of a song that has no cover.
    var pending = false

    static func == (a: Self, b: Self) -> Bool { a.id == b.id && a.image === b.image && a.pending == b.pending }
}

/// Title and artist of one song, equal while it is the same song (they cross-fade only on a new song).
struct SongLine: Equatable {
    let id: String
    let text: String

    static func == (a: Self, b: Self) -> Bool { a.id == b.id }
}

/// Another device plays: the name the mini player shows in its second line and the big player under the middle button.
struct MirroredDevice: Equatable {
    let label: String
    /// An SF Symbol name of the icon map (`iphone`, `ipad`, `display`, `tv`).
    let icon: String
}

/// How the queue repeats.
enum RepeatMode: Equatable {
    case off, all, one
}

/// **What the mini player and the sheet show about the current song.**
///
/// `PlayerNowPlaying` keeps it in step with the player model; the DEBUG stand-in (`DebugNowPlaying`) fills the same surface.
@MainActor
@Observable
final class NowPlayingSource {
    /// The id of the song; a new id is a song change.
    var id: String
    var title: String
    var artist: String
    /// The song's album, named in the big player's header; empty when it is not known.
    var album = ""
    /// The song's album and artist in the library (the core's `NowPart.album_id` / `artist_id`); `nil` when the song has
    /// no page here (another device's song, a stand-in): the title and artist lines are then not tappable.
    var albumId: String?
    /// What the queue was started from (a playlist, a mix, an artist …); nil for single songs and on another device.
    var context: PlayContext?
    var artistId: String?
    /// Everyone who plays on the song, as the core names them; the ones with an id have a page.
    var artists: [ArtistRef] = []
    var cover: UIImage?
    /// The cover is still loading (a song without one never sets it).
    var coverPending = false
    /// The last cover that was shown. It stays while the next song's is on its way, so a change goes from picture to picture.
    var coverHeld: SongCover?
    /// Counts the blurred covers that became ready (`CoverWash.prepare`), so the sheet re-reads the wash.
    var washRevision = 0
    /// **The ground the sheet shows**: the last finished wash and the song it was made for. A song change keeps the old
    /// one until the new is ready, so the ground is never flat and cross-fades once when the new one arrives.
    var wash: UIImage?
    var washSong = ""

    /// Takes the finished wash of `cover` for `song` (nothing when it is not ready yet: the old ground stays).
    func adoptWash(for cover: UIImage?, song: String) {
        guard let cover, let ready = CoverWash.cached(for: cover) else { return }
        wash = ready
        washSong = song
        washRevision += 1
    }
    /// `nil` while the cover's tone is not known: the mini player is then plain glass.
    var tints: SheetTints?
    var isPlaying: Bool
    /// What the player is waiting on or has given up on (the core's `now.loadingVisible` / `now.state`, read like the Mac bar
    /// does): the play buttons show a ring while `.loading`, the big player offers a retry on `.failed`.
    var phase: Phase = .ready
    enum Phase: Equatable { case ready, loading, failed }
    /// The core's sentence when a song does not play or something was skipped; `nil`: nothing to say.
    var problem: String?
    /// The song stopped because the server (or the network) was gone, and nobody has heard from it since: the open player asks now and then.
    var awaitsServer = false
    /// The sentence was read (it goes by itself after a while).
    var onProblemSeen: () -> Void = {}
    /// Starts the running song again after `.failed` (the core's play from a failed state).
    var onRetry: () -> Void = {}
    var isFavorite: Bool
    var shuffle: Bool = false
    var repeatMode: RepeatMode = .off
    var position: TimeInterval
    var duration: TimeInterval
    /// A finger holds the seek bar: the source must not move the position meanwhile.
    var scrubbing = false
    /// Set while another device plays and this source mirrors it; the transport actions then go to that device.
    var device: MirroredDevice?
    /// Another device's own song shows: its queue is not known here (Sonos sets only `device`, the queue stays known).
    var mirrored = false
    /// The device button: opens "Abspielen auf".
    var onDevices: () -> Void = {}

    /// The lyrics of the running song (the core's part; the views read only this).
    var lyrics = LyricsPart(trackId: nil, state: .missing, lines: [], current: nil)
    /// The sleep timer (the core's part): the choice, the end on the core's clock (`monoNow`) and the fade.
    var sleep = SleepPart(choice: .off, endsAt: nil, fading: false)
    /// The core's sleep menu (title and options in order, the chosen one marked); `nil` in the DEBUG stand-in.
    var sleepMenu: () -> SleepMenu? = { nil }
    var onSleep: (SleepChoice) -> Void = { _ in }
    /// Where the running song's download stands; `nil` while nothing of this iPhone's own plays.
    var download: () -> DownloadState? = { nil }
    var onDownload: () -> Void = {}
    /// How the running song comes ("FLAC 24/96", "AAC 256"), in the core's words; `nil` while it is not known or another
    /// device plays.
    var quality: () -> String? = { nil }
    var onRemoveDownload: () -> Void = {}
    /// "Mix zu diesem Song"; `nil` while another device plays.
    var onSongMix: () -> (() -> Void)? = { nil }
    /// The core's monotonic clock in seconds; `sleep.endsAt` is on it.
    var monoNow: () -> Double = { 0 }
    /// The queue: played, running and upcoming rows, shuffle and repeat, and the title of a removal that can be undone.
    var queue = QueuePart(rows: [], current: nil, repeat: .off, shuffle: false, undoTitle: nil, undoCount: 0)

    #if DEBUG && !os(tvOS)
    /// Proof runs only: a lifted queue row held by the script.
    var debugDrag: QueueDrag?
    #endif

    // The lyrics and queue actions (the player model's intents; the DEBUG stand-in edits its own copy).
    var onSeekToLyric: (Int) -> Void = { _ in }
    var onRetryLyrics: () -> Void = {}
    /// The synced line at a position in ms (the core's `lyricsLineAt`): the preview while the seek bar is held.
    var lyricsLineAt: (UInt64) -> Int? = { _ in nil }
    var onPlayFromQueue: (UInt64) -> Void = { _ in }
    var onRemoveFromQueue: (UInt64) -> Void = { _ in }
    /// Counts the rows taken out by hand and the clearings: each starts the undo notice's time anew.
    var queueRemovals = 0
    /// Row indices of `queue.rows`; `to` counted in the new order.
    var onMoveInQueue: (_ from: Int, _ to: Int) -> Void = { _, _ in }
    var onRestoreRemoved: () -> Void = {}
    var onDismissUndo: () -> Void = {}
    var onClearUpcoming: () -> Void = {}

    // The actions go to whoever drives the source: the DEBUG stand-in now, the player model (A6/R4) later.
    var onNext: () -> Void = {}
    var onPrevious: () -> Void = {}
    var onSeek: (TimeInterval) -> Void = { _ in }
    /// The transport actions of a real player; without them (DEBUG stand-in) the source flips its own flags.
    var onTogglePlay: (() -> Void)?
    var onToggleFavorite: (() -> Void)?
    var onToggleShuffle: (() -> Void)?
    var onCycleRepeat: (() -> Void)?
    /// The mini player was swiped away: playback stops and the pill goes (`nil` for the DEBUG stand-in, which cannot).
    var onDismiss: (() -> Void)?

    init(id: String = "", title: String, artist: String, cover: UIImage?, tints: SheetTints?,
         isPlaying: Bool = true, isFavorite: Bool = false, position: TimeInterval = 0, duration: TimeInterval = 1) {
        self.id = id
        self.title = title
        self.artist = artist
        self.cover = cover
        self.tints = tints
        self.isPlaying = isPlaying
        self.isFavorite = isFavorite
        self.position = position
        self.duration = duration
    }

    /// `tint/mini`, the tone of the mini player.
    var tint: SheetRGB? { tints?.mini }
    var progress: Double { duration > 0 ? min(max(position / duration, 0), 1) : 0 }

    /// The values the cross-fades of a song change follow.
    var coverValue: SongCover {
        if coverPending, let coverHeld { return coverHeld }
        return SongCover(id: id, image: cover, pending: coverPending)
    }
    var titleLine: SongLine { SongLine(id: id, text: title) }
    var artistLine: SongLine { SongLine(id: id, text: artist) }

    /// Play and pause; after a failure the same button starts the song again.
    func togglePlay() {
        if phase == .failed { onRetry(); return }
        if let onTogglePlay { onTogglePlay() } else { isPlaying.toggle() }
    }
    // Haptics as in Apple Music: a light tap for the heart, the selection tick for a mode that changes.
    func toggleFavorite() { SwiftlyHaptics.tap(.light); if let onToggleFavorite { onToggleFavorite() } else { isFavorite.toggle() } }
    func toggleShuffle() { SwiftlyHaptics.select(); if let onToggleShuffle { onToggleShuffle() } else { shuffle.toggle() } }
    func cycleRepeat() {
        SwiftlyHaptics.select()
        if let onCycleRepeat { onCycleRepeat(); return }
        switch repeatMode {
        case .off: repeatMode = .all
        case .all: repeatMode = .one
        case .one: repeatMode = .off
        }
    }
    func next() { onNext() }
    func previous() { onPrevious() }
}
