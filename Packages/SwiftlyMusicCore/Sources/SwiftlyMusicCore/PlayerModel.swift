import Foundation
import Observation

/// The `@MainActor @Observable` adapter of `PlayerVm`: `now` (the song, its state, the position anchor)
/// and `queue` are re-read when their part changes. The audio engine runs inside the core; the system
/// (interruptions, route, network) reports through the helpers below; all of them may be called from any thread's
/// main-actor hop.
@MainActor
@Observable
public final class PlayerModel {
    public private(set) var now: NowPart
    public private(set) var queue: QueuePart
    /// The lyrics of the running song; changes only when the state, the lines or the current line change.
    public private(set) var lyrics: LyricsPart
    /// The sleep timer: the choice, when it ends (the core's monotonic clock, nil while paused) and whether it fades.
    public private(set) var sleep: SleepPart
    /// How loud this device plays, for a slider; a remote player has its own volume (`ConnectModel`).
    public private(set) var volume: VolumePart

    /// The view model; `AlbumModel` and the session hand it to the core's album view models.
    @ObservationIgnored public let vm: PlayerVm
    @ObservationIgnored private var seen: UInt64
    /// Which rows and which text `queue` and `lyrics` hold: while they stay, the core sends only the new index.
    @ObservationIgnored private var queueVersion: UInt64
    @ObservationIgnored private var lyricsVersion: UInt64

    public init(vm: PlayerVm) {
        self.vm = vm
        self.seen = vm.version()
        self.now = vm.now()
        let queue = vm.queueSince(seen: nil)
        self.queueVersion = queue.version
        self.queue = QueuePart(rows: queue.rows ?? [], current: queue.current, repeat: queue.repeat,
                               shuffle: queue.shuffle, undoTitle: queue.undoTitle,
                               undoCount: queue.undoCount)
        let lyrics = vm.lyricsSince(seen: nil)
        self.lyricsVersion = lyrics.version
        self.lyrics = lyrics.part ?? LyricsPart(trackId: nil, state: .missing, lines: [], current: nil)
        self.sleep = vm.sleep()
        self.volume = vm.volume()
    }

    // MARK: Position

    /// The playing position in seconds now: `anchor.pos + anchor.rate * (monoNow - anchor.monoAt)`,
    /// on the core's own monotonic clock (`monoNow`, never the UI clock), kept inside `0...duration`.
    public func position() -> Double {
        let anchor = now.anchor
        let value = anchor.pos + anchor.rate * (vm.monoNow() - anchor.monoAt)
        return min(max(value, 0), now.duration ?? .infinity)
    }

    // MARK: Intents

    public func play() { vm.send(intent: .play) }
    public func pause() { vm.send(intent: .pause) }
    public func toggle() { vm.send(intent: .toggle) }
    public func stop() { vm.send(intent: .stop) }
    public func next() { vm.send(intent: .next) }
    public func previous() { vm.send(intent: .previous) }
    public func seek(to seconds: Double) { vm.send(intent: .seek(seconds: seconds)) }
    public func setShuffle(_ on: Bool) { vm.send(intent: .setShuffle(on: on)) }
    public func setRepeat(_ mode: Repeat) { vm.send(intent: .setRepeat(repeat: mode)) }
    public func cycleRepeat() { vm.send(intent: .cycleRepeat) }
    /// A heart was tapped: the host plans the smart downloads again (favourites are one of their kinds).
    @ObservationIgnored public var onFavouritesChanged: (() -> Void)?
    public func toggleFavourite() { vm.send(intent: .toggleFavourite); onFavouritesChanged?() }
    /// "Laden" / "Download entfernen" for the running song (state in `now.download`).
    public func download() { vm.send(intent: .download) }
    public func removeDownload() { vm.send(intent: .removeDownload) }
    /// "Mix zu diesem Song": the running song goes on, songs like it replace what came after it.
    public func songMix() { vm.send(intent: .songMix) }
    public func playFromQueue(_ entry: UInt64) { vm.send(intent: .playFromQueue(entry: entry)) }
    public func removeFromQueue(_ entry: UInt64) { vm.send(intent: .removeFromQueue(entry: entry)) }
    public func clearUpcoming() { vm.send(intent: .clearUpcoming) }
    /// The row at `from` ends up on row `to` (indices into `queue.rows`, `to` counted in the new order).
    /// For SwiftUI `onMove` pass `before > from ? before - 1 : before`.
    public func moveInQueue(from: Int, to: Int) {
        vm.send(intent: .moveInQueue(from: UInt32(clamping: from), to: UInt32(clamping: to)))
    }
    /// Puts the last removed song back, or the whole cleared queue (`queue.undoCount` songs).
    public func restoreRemoved() { vm.send(intent: .restoreRemoved) }
    /// The undo offer is over.
    public func dismissUndo() { vm.send(intent: .dismissUndo) }
    /// `now.notice` (a heart the server refused) was read.
    public func dismissNotice() { vm.send(intent: .dismissNotice) }
    /// A tap on a synced lyrics line: seeks to its start.
    public func seekToLyric(_ index: Int) { vm.send(intent: .seekToLyric(index: UInt32(clamping: index))) }
    /// The synced line sung at a position (the scrub preview); `nil` before the first line or without synced lyrics.
    public func lyricsLine(atMs positionMs: UInt64) -> Int? { vm.lyricsLineAt(positionMs: positionMs).map { Int($0) } }
    /// After `lyrics.state == .failed`.
    /// Starts, changes or cancels the sleep timer (5, 15, 30, 45, 60 minutes, end of the song, off).
    public func setSleepTimer(_ choice: SleepChoice) { vm.send(intent: .setSleepTimer(choice: choice)) }
    /// The core's menu: title and the options in order, the chosen one marked. `locale` is the language code.
    public func sleepMenu(locale: String = Locale.current.language.languageCode?.identifier ?? "en") -> SleepMenu {
        vm.sleepMenu(locale: locale)
    }
    /// The core's monotonic clock in seconds (the one `SleepPart.endsAt` is on).
    public func monoNow() -> Double { vm.monoNow() }

    public func retryLyrics() { vm.send(intent: .retryLyrics) }
    public func setVolume(_ volume: Double) { vm.send(intent: .setVolume(volume: volume)) }
    public func setMuted(_ muted: Bool) { vm.send(intent: .setMuted(muted: muted)) }
    public func setRadio(_ on: Bool) { vm.send(intent: .setRadio(on: on)) }
    public func setSettings(_ settings: PlayerSettings) { vm.setSettings(settings: settings) }

    // MARK: Host events

    /// Once at launch after sign-in: brings back the saved queue of the active account.
    public func restore() { vm.send(intent: .restore) }
    /// The active account changed (the session sends it when the core's accounts part rings).
    public func accountChanged() { vm.send(intent: .accountChanged) }
    public func networkChanged(_ connection: Connection) { vm.send(intent: .networkChanged(connection: connection)) }
    public func interruptionBegan() { vm.send(intent: .interruptionBegan) }
    public func interruptionEnded(shouldResume: Bool) { vm.send(intent: .interruptionEnded(shouldResume: shouldResume)) }
    public func outputLost() { vm.send(intent: .outputLost) }

    /// The tint feeder: the decoded 300 tier of `now.tintKey`.
    @discardableResult
    public func coverSeen(key: String, rgba: Data, width: Int, height: Int) -> CoverTint? {
        vm.coverSeen(key: key, rgba: rgba, width: UInt32(clamping: width), height: UInt32(clamping: height))
    }

    /// What changed, read off the main actor: a long queue is megabytes, and a frame has 8 ms.
    private struct Fresh: Sendable {
        var now: NowPart?
        var queue: QueueUpdate?
        var lyrics: LyricsUpdate?
        var sleep: SleepPart?
        var volume: VolumePart?
    }

    /// Returns when the calling Task is cancelled.
    public func observe() async {
        let vm = vm
        while !Task.isCancelled {
            guard let change = try? await vm.changed(seen: seen) else { return }
            let (parts, rows, text) = (change.parts, queueVersion, lyricsVersion)
            let fresh = await Task.detached(priority: .userInitiated) {
                Fresh(
                    now: parts & partPlayerNow() != 0 ? vm.now() : nil,
                    queue: parts & partPlayerQueue() != 0 ? vm.queueSince(seen: rows) : nil,
                    lyrics: parts & partPlayerLyrics() != 0 ? vm.lyricsSince(seen: text) : nil,
                    sleep: parts & partPlayerSleep() != 0 ? vm.sleep() : nil,
                    volume: parts & partPlayerVolume() != 0 ? vm.volume() : nil
                )
            }.value
            if Task.isCancelled { return }
            seen = change.version
            // All in one go, so the song and its place in the queue land in the same frame.
            if let part = fresh.now, part != now { now = part }
            if let update = fresh.queue { take(update) }
            if let update = fresh.lyrics { take(update) }
            if let part = fresh.sleep, part != sleep { sleep = part }
            if let part = fresh.volume, part != volume { volume = part }
        }
    }

    private func take(_ update: QueueUpdate) {
        queueVersion = update.version
        var next = queue
        if let rows = update.rows {
            next.rows = rows
        } else if next.current != update.current {
            // The rows stay; only those between the old and the new place are played or upcoming now.
            let place = update.current.map(Int.init)
            let old = next.current.map(Int.init) ?? 0
            let span = min(old, place ?? 0)...max(old, place ?? 0)
            for index in span.clamped(to: 0...max(0, next.rows.count - 1)) where next.rows.indices.contains(index) {
                next.rows[index].place = place.map { index == $0 ? .current : index < $0 ? .played : .upcoming } ?? .upcoming
            }
        }
        next.current = update.current
        next.repeat = update.repeat
        next.shuffle = update.shuffle
        next.undoTitle = update.undoTitle
        next.undoCount = update.undoCount
        queue = next
    }

    private func take(_ update: LyricsUpdate) {
        lyricsVersion = update.version
        if let part = update.part {
            lyrics = part
        } else if lyrics.current != update.current {
            lyrics.current = update.current
        }
    }
}
