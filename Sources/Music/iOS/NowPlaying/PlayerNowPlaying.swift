import Observation
import SwiftUI
import os
import SwiftlyDesign
import SwiftlyMusicCore
import UIKit

/// **Feeds the mini player and the Wiedergabe sheet from the player model.**
///
/// The views read one surface, `NowPlayingSource`. This class keeps one such source in step with
/// `PlayerModel.now`: title, artist, cover, tint (the core's `NowPart.tint`, else what the feeder
/// computed from the decoded cover), the artists, the play state, the core's sentence when a song fails, and the
/// position anchor. The source is `nil` while the queue is empty, so no player shows before something was
/// played. The transport actions of the source go to the player model.
@MainActor
@Observable
final class PlayerNowPlaying {
    /// The source the views read; `nil` while nothing is queued.
    private(set) var source: NowPlayingSource?
    /// The song that was playing when the pill was swiped away; the pill stays hidden while it is still that one and paused.
    private var dismissedTrack: String?

    @ObservationIgnored private let player: PlayerModel
    /// The other devices: while one plays and is mirrored, the source shows it and the buttons go to it.
    @ObservationIgnored private let connect: ConnectModel?
    @ObservationIgnored private var wasPlaying = false
    @ObservationIgnored private var loss = ServerLoss()
    @ObservationIgnored private var textReturn = TextReturn()
    /// Music is heard right now, here or on the device this one mirrors (the waves beside the running song).
    var sounds: Bool { source != nil && real.isPlaying }
    @ObservationIgnored private let real = NowPlayingSource(title: "", artist: "", cover: nil, tints: nil)
    @ObservationIgnored private var coverKey: URL?
    @ObservationIgnored private var coverTask: Task<Void, Never>?

    init(player: PlayerModel, connect: ConnectModel?) {
        self.player = player
        self.connect = connect
        // While another device plays (`connect.remote`), the buttons go to it; else to the local player.
        // Swiped away: only this iPhone lets go. While another device plays, the pill stays (it is not ours to stop).
        real.onDismiss = { [weak self, player] in
            guard let self, self.remote == nil else { return }
            self.dismissedTrack = player.now.trackId
            player.stop()
            #if DEBUG
            print("[music-mini] swiped away: playback stopped, pill hidden (track \(self.dismissedTrack ?? "-"))")
            #endif
            self.source = nil
        }
        real.onTogglePlay = { [weak self, player] in
            if let remote = self?.remote { remote.control(.toggle) } else { player.toggle() }
        }
        real.onRetry = { [weak self, player] in
            if self?.remote == nil { player.play() }
        }
        real.onToggleFavorite = { [weak self, player] in
            // While mirrored the heart belongs to the other device's song; the core sends it through the shared heart path.
            if let remote = self?.remote { remote.toggleRemoteFavourite() } else { player.toggleFavourite() }
        }
        real.onToggleShuffle = { [weak self, player] in
            if let remote = self?.remote { remote.control(.setShuffle(on: !(connect?.remote?.shuffle ?? false))) } else { player.setShuffle(!player.now.shuffle) }
        }
        real.onCycleRepeat = { [weak self, player] in
            if let remote = self?.remote {
                let next: Repeat = switch connect?.remote?.repeat ?? .off { case .off: .all; case .all: .one; case .one: .off }
                remote.control(.setRepeat(repeat: next))
            } else { player.cycleRepeat() }
        }
        real.onNext = { [weak self, player] in
            if let remote = self?.remote { remote.control(.next) } else { player.next() }
        }
        real.onPrevious = { [weak self, weak real, player] in
            #if DEBUG
            PreviousProbe.tap(player) { real?.onPrevious() }
            #endif
            if let remote = self?.remote { remote.control(.previous) } else { player.previous() }
        }
        real.onSeek = { [weak self, player] seconds in
            self?.sought = Sought(place: seconds, until: .now + Sought.patience)
            if let remote = self?.remote { remote.control(.seek(seconds: seconds)) } else { player.seek(to: seconds) }
        }
        #if !os(tvOS)
        real.onDevices = { AppCore.shared.deviceSheet.open() }
        #endif
        real.onSeekToLyric = { player.seekToLyric($0) }
        real.onProblemSeen = { player.dismissNotice() }
        real.onRetryLyrics = { player.retryLyrics() }
        real.lyricsLineAt = { player.lyricsLine(atMs: $0) }
        // The queue and the sleep timer are this iPhone's own: while another device is mirrored they are empty
        // (`applyRemote`) and their actions do nothing, so no tap starts or changes music here.
        real.onPlayFromQueue = { [weak self, player] in if self?.remote == nil { player.playFromQueue($0) } }
        real.onRemoveFromQueue = { [weak self, player] in if self?.remote == nil { player.removeFromQueue($0) } }
        real.onMoveInQueue = { [weak self, player] in if self?.remote == nil { player.moveInQueue(from: $0, to: $1) } }
        real.onRestoreRemoved = { [weak self, player] in if self?.remote == nil { player.restoreRemoved() } }
        real.onDismissUndo = { player.dismissUndo() }
        real.onClearUpcoming = { [weak self, player] in if self?.remote == nil { player.clearUpcoming() } }
        real.sleepMenu = { [weak self, player] in self?.remote == nil ? player.sleepMenu() : nil }
        real.onSleep = { [weak self, player] in if self?.remote == nil { player.setSleepTimer($0) } }
        real.download = { [weak self, player] in self?.remote == nil ? player.now.download : nil }
        real.quality = { [weak self, player] in self?.remote == nil ? player.now.quality : nil }
        real.onDownload = { [weak self, player] in if self?.remote == nil { player.download() } }
        real.onRemoveDownload = { [weak self, player] in if self?.remote == nil { player.removeDownload() } }
        real.onSongMix = { [weak self, player] in self?.remote == nil && player.now.trackId != nil ? { player.songMix() } : nil }
        real.monoNow = { player.monoNow() }
    }

    /// The connect model while a device is mirrored.
    private var remote: ConnectModel? {
        guard let connect, connect.remote?.song != nil else { return nil }
        return connect
    }

    /// Runs the player's loops and the sync with `now`. Returns when cancelled. The position clock is `clock()`.
    func run() async {
        async let own: Void = player.observe()
        async let sync: Void = follow()
        // The connect loop runs in the session (`MusicSession.run`).
        _ = await (own, sync)
    }

    /// Re-applies `now` whenever it (or a tint the feeder found) changes. Re-armed before each read, so no
    /// change is lost between the read and the next wait.
    private func follow() async {
        let (wake, ring) = AsyncStream.makeStream(of: Void.self, bufferingPolicy: .bufferingNewest(1))
        func arm() {
            withObservationTracking { apply() } onChange: { ring.yield() }
        }
        arm()
        for await _ in wake { arm() }
    }

    private func apply() {
        #if DEBUG
        PreviousProbe.changed(player)
        #endif
        if let connect, let mirrored = connect.remote, let song = mirrored.song {
            applyRemote(mirrored, song: song, position: connect.remotePosition())
            return
        }
        // Sonos: the player keeps the real song and position (they come from the speaker); only the label says where it plays.
        let sonos = connect?.sonosName.map { MirroredDevice(label: $0, icon: "speaker.wave.2") }
        if real.device != sonos { real.device = sonos }
        if real.mirrored { real.mirrored = false }
        let now = player.now
        // Navidrome: the queue goes to the server when the music stops here (another device can pick it up).
        if wasPlaying, !now.playing, connect?.output.control == .sharedQueue { connect?.saveQueue() }
        wasPlaying = now.playing
        guard now.trackId != nil else {
            if source != nil { source = nil }
            dismissedTrack = nil
            return
        }
        // After a swipe-away the pill stays gone until something plays again (the same song started anew, or another one).
        if let gone = dismissedTrack {
            if now.playing || now.trackId != gone { dismissedTrack = nil } else {
                if source != nil { source = nil }
                return
            }
        }
        let fresh = source == nil
        let newSong = real.id != (now.trackId ?? "")
        if newSong { sought = nil }
        put(\.id, now.trackId ?? "")
        #if DEBUG
        put(\.title, WorstCase.text(now.title))
        put(\.artist, WorstCase.text(now.artist ?? ""))
        #else
        put(\.title, now.title)
        put(\.artist, now.artist ?? "")
        #endif
        let album = now.album ?? ""
        if real.album != album { real.album = album }
        if real.albumId != now.albumId { real.albumId = now.albumId }
        if real.context != now.context { real.context = now.context }
        if real.artistId != now.artistId { real.artistId = now.artistId }
        if real.artists != now.artists { real.artists = now.artists }
        put(\.isPlaying, now.playing)
        let phase: NowPlayingSource.Phase = if case .failed = now.state { .failed } else if now.loadingVisible { .loading } else { .ready }
        if real.phase != phase { real.phase = phase }
        let lost = ServerLoss.stopped(now.state)
        // Read only while it matters, so the server's return wakes the player just then.
        let gone = loss.stands(song: now.trackId, lost: lost, round: lost ? ServerReturn.shared.round : 0)
        put(\.awaitsServer, gone)
        let problem = (lost && !gone ? nil : now.error) ?? now.notice
        if real.problem != problem { real.problem = problem }
        put(\.isFavorite, now.favourite)
        put(\.shuffle, now.shuffle)
        put(\.repeatMode, Self.mode(now.repeat))
        put(\.duration, now.duration ?? 0)
        if !real.scrubbing, let place = arrived(player.position()) { put(\.position, place) }
        let lyrics = player.lyrics
        if real.lyrics != lyrics { real.lyrics = lyrics }
        if textReturn.asksAgain(song: lyrics.trackId, failed: lyrics.state == .failed, round: ServerReturn.shared.round) { player.retryLyrics() }
        let queue = player.queue
        if real.queue != queue { real.queue = queue }
        let sleep = player.sleep
        if real.sleep != sleep { real.sleep = sleep }

        let address = (now.cover?.px1000 ?? now.cover?.px600 ?? now.cover?.px300).flatMap(URL.init(string:))
        CoverTintFeeder.shared.expect(address, key: now.tintKey)
        let tint = now.tint ?? CoverTintFeeder.shared.tint(for: now.tintKey)
        let tints = tint.map { SheetTints(mini: SheetRGB(rgb: $0.mini)) }
        if real.tints != tints { real.tints = tints }
        if address != coverKey { loadCover(address, newSong: newSong) }
        else if newSong { keepGround() }
        if fresh { source = real }
    }

    /// Writes only what is new: a write announces a change to every view that reads the value, equal or not.
    private func put<V: Equatable>(_ key: ReferenceWritableKeyPath<NowPlayingSource, V>, _ value: V) {
        if real[keyPath: key] != value { real[keyPath: key] = value }
    }

    private static func mode(_ r: Repeat) -> RepeatMode {
        switch r { case .off: .off; case .all: .all; case .one: .one }
    }

    /// Another device plays: its song, state and position (from the core's anchor) in the same surface.
    private func applyRemote(_ mirrored: RemotePart, song: RemoteSong, position: Double) {
        let fresh = source == nil
        let newSong = real.id != song.trackId
        let device = MirroredDevice(label: mirrored.device, icon: Self.icon(of: mirrored.kind))
        if real.device != device { real.device = device }
        if !real.mirrored { real.mirrored = true }
        put(\.id, song.trackId)
        put(\.title, song.title)
        put(\.artist, song.artist ?? "")
        // The same server: the song's album and artists have their pages here too, whoever plays.
        put(\.album, song.album ?? "")
        put(\.albumId, song.albumId)
        if real.context != nil { real.context = nil }
        if real.artistId != nil { real.artistId = nil }
        put(\.artists, song.artists)
        put(\.isPlaying, mirrored.phase == .playing)
        if real.phase != .ready { real.phase = .ready }
        if real.problem != nil { real.problem = nil }
        put(\.awaitsServer, false)
        put(\.isFavorite, song.favourite)
        put(\.shuffle, mirrored.shuffle)
        put(\.repeatMode, Self.mode(mirrored.repeat))
        put(\.duration, song.duration ?? 0)
        if !real.scrubbing { put(\.position, position) }
        // The core loads the lyrics of the mirrored song and follows its place.
        let lyrics = player.lyrics
        if real.lyrics != lyrics { real.lyrics = lyrics }
        // The other device's song has no queue or sleep timer here (the core sends no queue rows it could play); this
        // iPhone's own would show and act on the wrong music.
        let noQueue = QueuePart(rows: [], current: nil, repeat: mirrored.repeat, shuffle: mirrored.shuffle, undoTitle: nil, undoCount: 0)
        if real.queue != noQueue { real.queue = noQueue }
        let noSleep = SleepPart(choice: .off, endsAt: nil, fading: false)
        if real.sleep != noSleep { real.sleep = noSleep }

        let address = (song.cover?.px1000 ?? song.cover?.px600 ?? song.cover?.px300).flatMap(URL.init(string:))
        let key = (song.cover?.px300 ?? song.cover?.px600 ?? song.cover?.px1000)
        CoverTintFeeder.shared.expect(address, key: key)
        let tint = CoverTintFeeder.shared.tint(for: key)
        let tints = tint.map { SheetTints(mini: SheetRGB(rgb: $0.mini)) }
        if real.tints != tints { real.tints = tints }
        if address != coverKey { loadCover(address, newSong: newSong) }
        else if newSong { keepGround() }
        if fresh { source = real }
    }

    private static func icon(of kind: DeviceKind) -> String {
        switch kind {
        case .phone: "iphone"
        case .tablet: "ipad"
        case .tv: "tv"
        case .computer, .unknown: "display"
        }
    }

    /// What a new cover address does to the shown picture, in the same pass that set the song's id: a picture in memory
    /// shows at once; a new song without one shows no cover until it is loaded (never the old song's cover under the
    /// new id, which would fade in and then swap); the same song keeps its picture until the new one is there.
    enum CoverStep: Equatable {
        case show(CGImage)
        case clear
        case keep
    }

    static func coverStep(address: URL?, inMemory: CGImage?, newSong: Bool) -> CoverStep {
        guard address != nil else { return .clear }
        if let inMemory { return .show(inMemory) }
        return newSong ? .clear : .keep
    }

    @ObservationIgnored private var sought: Sought?

    private func loadCover(_ address: URL?, newSong: Bool) {
        coverKey = address
        coverTask?.cancel()
        // A new song fades its cover, words and ground: at the full rate while someone looks.
        if newSong, UIApplication.shared.applicationState == .active { SwiftlyFullRate.hold(for: 0.7); MotionCounter.span("Songwechsel", seconds: 0.6) }
        let step = Self.coverStep(address: address, inMemory: address.flatMap(ImageCache.shared.cachedCGImage), newSong: newSong)
        switch step {
        case .clear:
            real.cover = nil
            real.coverPending = address != nil
            if address == nil { real.coverHeld = nil } else { letGo(of: address) }
            if address == nil { real.wash = nil; real.washSong = "" }   // no picture, no ground to keep
        case .keep: break
        case .show(let bitmap):
            let picture = UIImage(cgImage: bitmap, scale: 1, orientation: .up)
            show(picture)
            coverTask = Task { [weak self] in
                await CoverWash.prepare(picture)
                if let self, self.coverKey == address { self.real.adoptWash(for: picture, song: self.real.id) }
            }
            return
        }
        guard let address else { return }
        coverTask = Task { [weak self] in
            // The picture memory fetches and decodes; its hook hands the thumbnail to the tint feeder.
            guard let bitmap = await ImageCache.shared.loadCGImage(address) else {
                // The picture never comes (no image on the server, a failed load): the same as a song without one, so the
                // old song's ground does not stay under the new song.
                guard let self, !Task.isCancelled, self.coverKey == address else { return }
                self.real.coverPending = false
                self.real.wash = nil
                self.real.washSong = ""
                return
            }
            guard !Task.isCancelled else { return }
            // Ready to draw before it reaches the main thread (the picture is decoded by the cache; this converts it to
            // the display format in a background task), so the first draw of the cover costs the commit nothing.
            let raw = UIImage(cgImage: bitmap, scale: 1, orientation: .up)
            let picture = await raw.byPreparingForDisplay() ?? raw
            guard let self, self.coverKey == address else { return }
            self.show(picture)
            // The blurred cover for the sheet's ground, made off the main thread before anyone opens the sheet.
            await CoverWash.prepare(picture)
            if self.coverKey == address { self.real.adoptWash(for: picture, song: self.real.id) }
        }
    }

    /// The next song of the same album has the same picture: the ground stays and belongs to the new song from now on.
    private func keepGround() {
        if real.wash != nil, real.cover != nil, !real.coverPending { real.washSong = real.id }
    }

    private func show(_ picture: UIImage) {
        real.cover = picture
        real.coverPending = false
        real.coverHeld = SongCover(id: real.id, image: picture)
    }

    /// The old cover waits for the new one, but not for ever: on a slow line it would name the wrong album.
    private func letGo(of address: URL?) {
        Task { [weak self] in
            try? await Task.sleep(for: .seconds(2))   // token-lint: allow patience with a slow line, not a motion
            guard let self, self.coverKey == address, self.real.coverPending else { return }
            self.real.coverHeld = nil
        }
    }

    /// Where the finger let the time bar go, until the player is there: its old place in between made the bar jump back.
    private struct Sought {
        let place: TimeInterval
        let until: ContinuousClock.Instant
        /// How near counts as there, and how long the finger's place stands without an answer.
        static let near: TimeInterval = 1.5   // token-lint: allow seek tolerance
        static let patience: Duration = .seconds(1)
    }

    /// The player's place, or nil while it is still on its way to where the finger let go.
    private func arrived(_ place: TimeInterval) -> TimeInterval? {
        guard let goal = sought else { return place }
        guard abs(place - goal.place) < Sought.near || .now >= goal.until else { return nil }
        sought = nil
        return place
    }

    /// The position while the sound runs, from the core's anchor; ten times a second is enough for a 2 pt line.
    /// Only the open sheet shows the position, so the root runs this only while the sheet stands and the scene is
    /// active (`MusicRoot`), and cancels it otherwise: no wake-ups or core calls in the background or with the sheet shut.
    func clock() async {
        while !Task.isCancelled {
            if source != nil, real.isPlaying, !real.scrubbing,
               let place = arrived(connect?.remote != nil ? (connect?.remotePosition() ?? real.position) : player.position()) {
                real.position = place
            }
            try? await Task.sleep(for: .milliseconds(100))
        }
    }
}

extension SheetRGB {
    /// From the core's tint bytes.
    init(rgb: Rgb) {
        self.init(red: Double(rgb.r) / 255, green: Double(rgb.g) / 255, blue: Double(rgb.b) / 255)
    }
}

#if DEBUG
/// **Measurement of the Zurück rule (DEBUG only).** Every Previous tap and, for 6 s after it, every change of the player's
/// `now`: the position the UI sees (`anchor.pos + rate * dt`), the anchor, the state, the song and the queue index.
/// With `SWIFTLY_PREVIOUS_LOG=<file>` each goes as one TSV line to that file (`kind mono shown anchor-pos anchor-rate
/// anchor-at state song entry queue-index queue-count`; kind `tap` or `now`), read by `PreviousRuleTests`, never by the
/// app. Without it they go to os_log (subsystem `de.paulherter.swiftly.music`, category `PreviousProbe`; read with
/// `log show --predicate 'category == "PreviousProbe"'` on the simulator).
///
/// `SWIFTLY_PREVIOUS_TWICE_MS=<ms>` repeats every Previous tap once from inside the app after that many milliseconds
/// (the second tap of a double tap). XCUITest cannot send two taps closer than the player sheet's run loop settles
/// (measured 08.12.: 1.7 s between the intents even with every idle wait off), the rule allows 3 s.
@MainActor
enum PreviousProbe {
    private static let log = Logger(subsystem: "de.paulherter.swiftly.music", category: "PreviousProbe")
    private static let path = ProcessInfo.processInfo.environment["SWIFTLY_PREVIOUS_LOG"]
    private static let twiceMs = ProcessInfo.processInfo.environment["SWIFTLY_PREVIOUS_TWICE_MS"].flatMap(Double.init)
    private static var until: Double = 0
    private static var repeating = false

    static func tap(_ player: PlayerModel, again: @escaping @MainActor () -> Void) {
        until = player.vm.monoNow() + 6
        emit("tap", player)
        guard let twiceMs, !repeating else { repeating = false; return }
        repeating = true
        DispatchQueue.main.asyncAfter(deadline: .now() + twiceMs / 1000) { again() }
    }

    static func changed(_ player: PlayerModel) {
        guard player.vm.monoNow() < until else { return }
        emit("now", player)
    }

    private static func emit(_ kind: String, _ player: PlayerModel) {
        let now = player.now, a = now.anchor
        func f(_ v: Double) -> String { String(format: "%.3f", v) }
        let fields = [kind, f(player.vm.monoNow()), f(player.position()), f(a.pos), f(a.rate), f(a.monoAt), "\(now.state)",
                      now.trackId ?? "-", now.entry.map(String.init) ?? "-", player.queue.current.map(String.init) ?? "-",
                      String(player.queue.rows.count)]
        guard let path else {
            log.notice("PREVIOUS \(fields.joined(separator: " "), privacy: .public)")
            return
        }
        let line = fields.joined(separator: "\t") + "\n"
        if let h = FileHandle(forWritingAtPath: path) {
            h.seekToEndOfFile(); h.write(Data(line.utf8)); h.closeFile()
        } else {
            try? line.write(toFile: path, atomically: true, encoding: .utf8)
        }
    }
}
#endif

/// **Whether "the connection broke off" is still true.** The core's sentence belongs to a failure and stays until something plays;
/// a server that has answered since makes it wrong. The song stays stopped: music never starts by itself minutes later.
struct ServerLoss {
    private var song: String?
    /// `ServerReturn.round` when the song stopped.
    private var since: Int?

    /// Stopped for want of the server or the network, not because of the song.
    static func stopped(_ state: PlayState) -> Bool {
        switch state {
        case .failed(reason: .offline), .failed(reason: .engine(kind: .network)): true
        default: false
        }
    }

    mutating func stands(song now: String?, lost: Bool, round: Int) -> Bool {
        guard lost else { since = nil; return false }
        if since == nil || song != now { since = round; song = now }
        return since == round
    }
}

/// **Lyrics that did not come while the server was away are asked for again once it is back**, one time per return. The failure may
/// arrive before the return or after it: a request sent into a silent server gives up only seconds later.
struct TextReturn {
    private var song: String?
    /// `ServerReturn.round` when the lyrics were last asked for.
    private var asked = 0

    mutating func asksAgain(song now: String?, failed: Bool, round: Int) -> Bool {
        if song != now { (song, asked) = (now, round) }
        guard now != nil, failed, round != asked else { return false }
        asked = round
        return true
    }
}
