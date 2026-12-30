#if DEBUG || SWIFTLY_PROBE
import SwiftUI
import UIKit

/// **Headless driver for the player, DEBUG only** (launch argument `-SheetScript <output folder>`, probes to
/// `-SheetProbeFile <file>`). It opens and closes the player and its panes as the buttons do, takes screenshots and exits. What a
/// finger does (pull up, pull down, catch) is the system's and is measured with real touches (`PlayerCloseGestureTests`).
enum SheetScript {
    @MainActor static func runIfRequested(sheet: SheetState, now: NowPlayingSource?, current: @escaping @MainActor () -> NowPlayingSource? = { nil },
                                         select: (Region) -> Void = { _ in }) async {
        guard var output = UserDefaults.standard.string(forKey: "SheetScript") else { return }
        // `-SheetScript device`: on a phone there is no free folder to name, so the pictures go to the app's tmp folder.
        if output == "device" { output = NSTemporaryDirectory() + "sheet-script" }
        try? FileManager.default.createDirectory(atPath: output, withIntermediateDirectories: true)
        func wait(_ ms: Int) async { try? await Task.sleep(for: .milliseconds(ms)) }
        func scenario(_ name: String) { SheetProbe.mark("scenario \(name)") }
        FrameMeter.shared.install()
        // Not in the hitch run: the rate probe looks up the caller's symbols at every display link that starts, 20 ms on the
        // main thread right when a swap begins, and the run would report the probe's own work as a hang of the app.
        if UserDefaults.standard.string(forKey: "SheetPanes") != "hitch" { FrameRateProbe.install() }
        SheetProbe.mark("launch script-start")
        // `-SheetFirstDelay <ms>`: how long after the script starts the first open comes (default 900), `-SheetFirstOnly 1`:
        // stop after the first open and close (the first-open statistics).
        let firstDelay = UserDefaults.standard.object(forKey: "SheetFirstDelay") != nil ? UserDefaults.standard.integer(forKey: "SheetFirstDelay") : 900
        await wait(firstDelay)
        // A screenshot is one 200 ms main-thread pass of its own: no pictures in the statistics run.
        let firstOnly = UserDefaults.standard.bool(forKey: "SheetFirstOnly")
        // `-SheetGestures` is a statistics run too: its picture would be a 200 ms pass right before the first open.
        if !firstOnly && !UserDefaults.standard.bool(forKey: "SheetGestures") { shot("\(output)/closed.png") }

        // Lyrics and queue (`-SheetPanes 1`): open, show each pane, take the proof pictures, exit.
        // The hitch run waits (up to 90 s) until a song plays: the queue and the lyrics need a source.
        if UserDefaults.standard.string(forKey: "SheetPanes") == "hitch" {
            for _ in 0 ..< 180 where (now ?? current()) == nil { await wait(500) }
        }
        if UserDefaults.standard.string(forKey: "SheetPanes") != nil, let now = now ?? current() {
            await panes(sheet: sheet, now: now, output: output, wait: wait)
            exit(0)
        }

        // `-SheetGestures 1`: the motion statistics in one run, no pictures: first
        // open, close, warm open, the panes, then 2 s of the closed player (body counters).
        if UserDefaults.standard.bool(forKey: "SheetGestures") {
            // The player's position clock: the real source writes the position ten times a second while a song plays, and
            // the sim's restored queue does not play, so the script does it on whichever source the root shows.
            let clock = Task { @MainActor in
                while !Task.isCancelled {
                    try? await Task.sleep(for: .milliseconds(100))
                    if let shown = current(), !shown.scrubbing { shown.position = min(shown.position + 0.1, max(shown.duration - 1, 0)) }
                }
            }
            defer { clock.cancel() }
            scenario("first-open")
            sheet.send(.open)
            await wait(1100)
            scenario("close")
            sheet.send(.close)
            await wait(1100)
            scenario("warm-open")
            sheet.send(.open)
            await wait(1100)
            scenario("close-2")
            sheet.send(.close)
            await wait(1100)
            // The swaps to queue and lyrics, each way twice, then a turn in the middle.
            scenario("open-3")
            sheet.send(.open)
            await wait(1500)
            for (pane, name) in [(SheetState.Pane.queue, "queue"), (.lyrics, "lyrics"), (.queue, "queue-2"), (.lyrics, "lyrics-2")] {
                scenario("\(name)-in")
                sheet.send(.pane(pane))
                await wait(900)
                scenario("\(name)-out")
                sheet.send(.pane(.player))
                await wait(900)
            }
            if let shown = current() {
                scenario("pause"); shown.isPlaying = false; await wait(1100)
                scenario("play"); shown.isPlaying = true; await wait(1100)
            }
            scenario("close-3")
            sheet.send(.close)
            await wait(1100)
            scenario("closed-2s")
            await wait(2000)
            // The render side, apart from the timed runs (a census walks the whole layer tree).
            sheet.send(.open); await wait(1300); FrameRateProbe.census("open")
            sheet.send(.pane(.queue)); await wait(140); FrameRateProbe.census("queue-mid"); await wait(900); FrameRateProbe.census("queue")
            sheet.send(.pane(.lyrics)); await wait(1100); FrameRateProbe.census("lyrics")
            SheetProbe.mark("scenario done")
            await wait(200)
            exit(0)
        }

        // `-SheetGround 1` (with `-DebugSongs`): the ground proof (HINTERGRUND-APPLE.md): open, each song 6 s with a
        // picture, then a pause, for a screen recording taken outside.
        if UserDefaults.standard.bool(forKey: "SheetGround"), let now {
            sheet.send(.open)
            await wait(1300)
            for i in 0..<3 {
                await wait(1500)
                shot("\(output)/ground-\(i).png")
                await wait(4500)
                if i < 2 { now.next() }
            }
            now.togglePlay()
            scenario("ground-paused")
            await wait(3000)
            shot("\(output)/ground-paused.png")
            exit(0)
        }

        scenario("tap-open")
        sheet.send(.open)
        await wait(1300)
        if !firstOnly { shot("\(output)/open.png") }
        if firstOnly {
            scenario("second-close")
            sheet.send(.close)
            await wait(1100)
            scenario("second-open")
            sheet.send(.open)
            await wait(1100)
            // `-SheetTabs 1`: switch the places with the sheet closed (a place's first show builds it).
            if UserDefaults.standard.bool(forKey: "SheetTabs") {
                scenario("tabs-close")
                sheet.send(.close)
                await wait(1100)
                for (name, place) in [("tab-library-first", Region.library), ("tab-search-first", .search), ("tab-start", .start),
                                      ("tab-library-again", .library)] {
                    scenario(name)
                    select(place)
                    await wait(700)
                }
                scenario("tabs-end")
            }
            SheetProbe.mark("scenario done")
            exit(0)
        }

        // Repeats of the plain open and close, for the hitch statistics (`-SheetRepeat <n>`, default 5).
        for i in 1...max(UserDefaults.standard.integer(forKey: "SheetRepeat"), 5) {
            scenario("close-\(i)")
            sheet.send(.close)
            await wait(1100)
            scenario("open-\(i)")
            sheet.send(.open)
            await wait(1100)
        }

        // Song changes with the sheet open (A4): next comes from the right, previous from the left, a second
        // change inside the first takes over the running motion. The probe lines `carousel …` carry the
        // per-frame coverage and overlap of the covers.
        if let now {
            scenario("song-next")
            now.next()
            await wait(160)
            shot("\(output)/change-mid.png")
            await wait(1100)
            scenario("song-previous")
            now.previous()
            await wait(1100)
            scenario("song-next-twice")
            now.next()
            await wait(120)
            now.next()
            await wait(1300)
            shot("\(output)/open-after.png")
        }

        scenario("tap-close")
        sheet.send(.close)
        await wait(1300)

        // A change while the sheet is closed: the mini player's cover slides, the title and artist cross-fade.
        if let now {
            scenario("song-next-closed")
            now.next()
            await wait(150)
            shot("\(output)/mini-mid.png")
            await wait(1000)
        }

        SheetProbe.mark("scenario done")
        try? "done phase=\(sheet.phase)".write(toFile: "\(output)/done.txt", atomically: true, encoding: .utf8)
        exit(0)
    }

    /// The pane scenarios: lyrics following the song, a tap on a line, the queue open, a lifted row and the move.
    @MainActor private static func panes(sheet: SheetState, now: NowPlayingSource, output: String,
                                         wait: (Int) async -> Void) async {
        FrameMeter.shared.install()
        SheetProbe.mark("scenario first-open")
        sheet.send(.open)
        await wait(1300)
        shot("\(output)/open.png")

        // `-SheetPanes hitch` (with `-MusicHitchLog 1 -MusicHitchDir <dir>`): N2, queue and lyrics in and out three times each,
        // one hitch window per move, no pictures and no UI-test queries (they inflate the frames); then exit.
        if UserDefaults.standard.string(forKey: "SheetPanes") == "hitch" {
            #if DEBUG
            await wait(2000)
            MainStallWatch.start()
            MusicHitchLog.mark("begin idle"); await wait(4000); MusicHitchLog.mark("end idle")
            for (pane, name) in [(SheetState.Pane.queue, "Warteschlange"), (.lyrics, "Songtext")] {
                for _ in 0 ..< 3 {
                    MusicHitchLog.mark("begin \(name) auf"); sheet.send(.pane(pane)); await wait(1500); MusicHitchLog.mark("end \(name) auf"); SheetProbe.mark("scenario \(name)-auf")
                    await wait(800)
                    MusicHitchLog.mark("begin \(name) zu"); sheet.send(.pane(.player)); await wait(1500); MusicHitchLog.mark("end \(name) zu"); SheetProbe.mark("scenario \(name)-zu")
                    await wait(800)
                }
            }
            await wait(1500)
            #endif
            exit(0)
        }

        // `-SheetPanes queue`: only the queue's motion (for a screen recording): in, wait, back, wait.
        if UserDefaults.standard.string(forKey: "SheetPanes") == "queue" {
            await wait(700)
            // Each picture is a pass of its own (about 0.2 s), so the series reads as a slow motion of the first second.
            // `-SheetRecord 1`: a screen recording runs, so no pictures in between (each would stall the motion it records).
            let record = UserDefaults.standard.bool(forKey: "SheetRecord")
            sheet.send(.pane(.queue))
            if !record { for i in 1...6 { shot("\(output)/queue-in-\(i).png") } }
            await wait(1200)
            shot("\(output)/queue.png")
            sheet.send(.pane(.player))
            if !record { for i in 1...6 { shot("\(output)/queue-out-\(i).png") } }
            await wait(1200)
            exit(0)
        }

        SheetProbe.mark("scenario lyrics")
        sheet.send(.pane(.lyrics))
        await wait(900)
        shot("\(output)/lyrics-1.png")
        now.position = 40   // line 10 (4 s a line): the view follows
        await wait(1500)
        shot("\(output)/lyrics-2.png")
        now.onSeekToLyric(3)
        await wait(1200)
        shot("\(output)/lyrics-after-tap.png")

        SheetProbe.mark("scenario queue")
        sheet.send(.pane(.queue))
        await wait(900)
        shot("\(output)/queue.png")
        let up = now.queue.rows.filter { $0.place == .upcoming }
        #if DEBUG
        if let first = up.first, up.count > 2 {
            SheetProbe.mark("scenario queue-drag")
            now.debugDrag = QueueDrag(id: first.entry, from: 0, to: 2, y: 2 * QueueMetric.rowHeight - 6)
            await wait(500)
            shot("\(output)/queue-drag.png")
            now.debugDrag = nil
            now.onMoveInQueue(now.queue.rows.firstIndex { $0.entry == first.entry } ?? 1, (now.queue.rows.firstIndex { $0.entry == first.entry } ?? 1) + 2)
            await wait(500)
            shot("\(output)/queue-after-move.png")
            now.onRemoveFromQueue(up[1].entry)
            await wait(500)
            shot("\(output)/queue-removed.png")
        }
        #endif
        SheetProbe.mark("scenario back")
        sheet.send(.pane(.player))
        await wait(900)
        shot("\(output)/back.png")
        sheet.send(.close)
        await wait(1300)
        SheetProbe.mark("scenario done")
        try? "done phase=\(sheet.phase)".write(toFile: "\(output)/done.txt", atomically: true, encoding: .utf8)
    }

    /// Renders the key window with its blur layers into a PNG.
    @MainActor private static func shot(_ path: String) {
        let scene = UIApplication.shared.connectedScenes.compactMap { $0 as? UIWindowScene }.first
        guard let window = scene?.windows.first(where: \.isKeyWindow) ?? scene?.windows.first else { return }
        let image = UIGraphicsImageRenderer(bounds: window.bounds).image { _ in
            window.drawHierarchy(in: window.bounds, afterScreenUpdates: true)
        }
        try? image.pngData()?.write(to: URL(fileURLWithPath: path))
    }
}
#endif
