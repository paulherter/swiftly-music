import SwiftlyDesign
import SwiftUI

/// **The big player.** Song, lyrics and queue are ONE page: cover, title, heart and "…" travel between their large and their
/// small place, a pane fades in below them, everything below stands still (`SheetPanes.swift`).
///
/// It stands in the shared cover (`MusicPlayerCover`): the system brings it out of the mini player, hangs it on the finger and
/// takes it back. The state and every transition live in `SheetState`.
struct NowPlayingSheet: View {
    @Bindable var sheet: SheetState
    let now: NowPlayingSource
    let geo: SheetGeometry
    /// Reads nothing that changes while something moves in here: not the head, not the position. The layers below read what
    /// they need themselves, so a tick of the clock re-runs only the small view that shows it (`SeekRow`).
    var body: some View {
        let _ = now.washRevision   // the ground arrives off the main thread; this re-reads it
        let _ = SheetProbe.body("NowPlayingSheet")
        ZStack(alignment: .topLeading) {
            PlayerGround(wash: now.wash)
                .frame(width: geo.openCardSize.width, height: geo.openCardSize.height)
                .allowsHitTesting(false)
                .accessibilityHidden(true)

            // Under the content: title, heart and "…" travel past the cover and stay in front of it.
            Color.clear
                .modifier(SheetCoverFlight(sheet: sheet, geo: geo, song: now.coverValue))
                .allowsHitTesting(false)
                .accessibilityHidden(true)

            SheetContent(sheet: sheet, now: now, geo: geo, menu: $sheet.menu, lyricsFull: $sheet.lyricsFull)
                .offset(y: geo.full.minY)

            #if DEBUG
            // Test aid: which song's ground stands on the card, next to the song that plays ("<ground>|<song>").
            Color.clear.frame(width: 2, height: 2)
                .accessibilityElement()
                .accessibilityIdentifier("player.ground")
                .accessibilityValue("\(now.washSong)|\(now.id)")
                .allowsHitTesting(false)
            // Test aid: the player's drawn place (its frame) and the geometry ("<full.minY>|<full.height>|<bottom inset>").
            Color.clear
                .frame(width: geo.openCardSize.width, height: geo.openCardSize.height)
                .accessibilityElement()
                .accessibilityIdentifier("player.card")
                .accessibilityValue(String(format: "%.1f|%.1f|%.1f", geo.full.minY, geo.full.height, geo.bottomInset))
                .allowsHitTesting(false)
            #endif

            if sheet.carriesMenus || sheet.menu != nil {
                PlayerMenus(sheet: sheet, now: now, geo: geo, menu: $sheet.menu).frame(height: geo.full.maxY).zIndex(1)
            }
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
        // One named container, so a check can tell the player's controls from same-named ones on the page below.
        .accessibilityElement(children: .contain)
        .accessibilityIdentifier("wiedergabe")
        // The big cover sinks when the music pauses. While a song loads it stays as it is: nothing was paused.
        .onChange(of: now.isPlaying || now.phase == .loading, initial: true) { old, on in
            // The first call only tells a new player where to stand.
            sheet.playing(on, moves: old != on)
        }
        #if DEBUG
        // Proof run only (`-MusicProofSheet more|sleep|devices|playlist`): that sheet over the player (`MusicPlayerCover` opens it).
        .task {
            guard sheet.stage, let which = UserDefaults.standard.string(forKey: "MusicProofSheet") else { return }
            try? await Task.sleep(for: .seconds(1.5))
            switch which {
            case "more": sheet.menu = .more
            case "sleep": sheet.menu = .sleep
            case "devices": AppCore.shared.deviceSheet.open()
            case "playlist": AppCore.shared.session.playlistEditModel().openAdd(.songs(ids: [now.id]))
            default: break
            }
        }
        #endif
    }
}

/// The player's own sheets ("…", sleep timer) and the app's (`MusicSheets`) over it. The player ignores the safe areas, so they
/// are given back here.
private struct PlayerMenus: View {
    let sheet: SheetState
    let now: NowPlayingSource
    let geo: SheetGeometry
    @Binding var menu: PlayerMenu?

    var body: some View {
        ZStack {
            PlayerSheets(sheet: sheet, now: now, menu: $menu)
            MusicSheets()
        }
        .safeAreaPadding(EdgeInsets(top: geo.full.minY, leading: 0, bottom: geo.bottomInset, trailing: 0))
        .musicMenuSheetLook()
    }
}

/// **The app's sheets and notices that can stand over any place and over the open player**: devices, Sonos, a playlist to add to
/// (with the artists and every short list), the full-screen menu, and what a device or a download has to say. The root shows them;
/// while the player covers the root, the player does (`SheetState.carriesMenus`).
struct MusicSheets: View {
    /// iPad and Mac show the short notes over the floating player (`WideNotes`).
    @Environment(\.wide) private var wide
    /// The settings sheet covers the root and brings its own menu and its own word on downloads.
    var underSettings = false
    private let session = AppCore.shared.session

    var body: some View {
        ZStack(alignment: .top) {
            if let connect = session.connect {
                DeviceSheetHost(state: AppCore.shared.deviceSheet, connect: connect, session: session)
                    .ignoresSafeArea()
                SonosHostView(connect: connect)
                    .ignoresSafeArea()
            }
            // Zu Playlist hinzufügen, name question, confirm, note: above everything but the device sheet.
            PlaylistEditHost(model: session.playlistEditModel())
            if !underSettings { MusicFullMenuHost() }
            // Short notices sit under the clock, like the toast (`SwiftlyToast`, placement .top): never over the tab bar or the mini player.
            if !wide, let connect = session.connect { ConnectNoticeBar(connect: connect) }   // the toast brings its own distance
            if !underSettings, !wide {
                AfterConnectNotice(connect: session.connect) { DownloadNoticeBar(downloads: session.smartDownloads) }
            }
        }
    }
}

/// Growth cap for the fixed-height rows of the player (title, times, device name): the largest size whose lines still fit.
let playerTextCap = DynamicTypeSize.xxxLarge

/// The sheet's own content, laid out for the open sheet (`SheetRows`); the cover is not part of it (it flies).
private struct SheetContent: View {
    let sheet: SheetState
    let now: NowPlayingSource
    let geo: SheetGeometry
    /// The player's own sheets, drawn above everything (`PlayerMenus`).
    @Binding var menu: PlayerMenu?
    @Binding var lyricsFull: Bool

    private static let grabber = CGSize(width: 36, height: 5)   // token-lint: allow template: grabber
    private static let grabberTop: CGFloat = 4      // token-lint: allow template: grabber
    private static let paneGap: CGFloat = 8         // token-lint: allow small cover to pane, no token yet
    private static let phoneGap: CGFloat = 21       // token-lint: allow template: back and forward 83 from the middle
    private static let modeGlyph: CGFloat = 22      // token-lint: allow template: shuffle and repeat
    private static let modeReach: CGFloat = 11      // token-lint: allow template: their glyphs stand on the column's edges
    private static let placeStep: CGFloat = 112 / 346   // token-lint: allow template: middle to middle, 112 in the column of a 402 wide phone
    private static let placeMiddle: CGFloat = 16    // token-lint: allow template: glyphs of the bottom row, from its top
    private static let placeNameMiddle: CGFloat = 40   // token-lint: allow template: name of the device, from its top
    private static let placeName: CGFloat = 120     // token-lint: allow template: longest name of a device
    private static let toastGap: CGFloat = 11       // token-lint: allow template: failure line above the title
    private static let toastRise: CGFloat = 6       // token-lint: allow template motion: notice comes 6 from below

    var body: some View {
        let _ = SheetProbe.body("SheetContent")
        let _ = SheetProbe.mark("content pane=\(sheet.pane)")
        ZStack(alignment: .topLeading) {
            // What a pull on the full-screen lyrics lands on, around the text.
            Color.clear.contentShape(Rectangle()).gesture(leaveFull, isEnabled: fullShown)
            pane
            // Over the pane: its own height reaches behind the controls.
            base
            // Over the pane: under the rows of an open queue nobody could read it.
            ProblemLine(now: now, rise: Self.toastRise)
                .frame(width: geo.full.width, height: problemBottom + SwiftlyPartsTheme.toastBottom)
                .accessibilitySortPriority(2)
            head
        }
        .frame(width: geo.full.width, height: geo.full.height, alignment: .topLeading)
        .animation(Motion.change, value: fullShown)
        .onChange(of: sheet.pane) { _, pane in if pane != .lyrics { lyricsFull = false } }
        #if DEBUG
        .onChange(of: ProofSteps.shared.step) { _, step in
            // Proof run (`-MusicProofSongsUI`): the "…" sheet, then the sleep timer's.
            menu = step == "player-menu" ? .more : step == "sleep-level" ? .sleep : nil
        }
        #endif
        .accessibilityAction(.escape) { sheet.send(.close) }
    }

    /// The pane is laid out at its full-screen height once; the toggle moves only its mask (`PaneSize`).
    private var pane: some View {
        PaneHost(sheet: sheet, now: now, fullLyrics: fullShown, size: paneSize,
                 normalVisible: paneVisible(full: false), headBelow: headBelow, run: paneRun)
            .modifier(HeadFade(sheet: sheet, toward: true, from: HeadChoreo.paneFrom, to: HeadChoreo.paneTo))
            .frame(width: geo.wide ? geo.column.width : geo.full.width, height: paneSize.height)
            .frame(width: geo.full.width, alignment: geo.landscape ? .leading : .center)
            .padding(.leading, geo.landscape ? geo.column.minX : 0)
            .offset(y: paneTop)
            .allowsHitTesting(sheet.pane != .player)
            .modifier(ReadingOrder(priority: 5))
    }

    private var head: some View {
        PlayerHead(sheet: sheet, now: now, geo: geo, fullOn: fullShown,
                       toggleFull: { withAnimation(Motion.change) { lyricsFull.toggle() } }, more: { menu = .more })
            .gesture(leaveFull, isEnabled: fullShown)
            .modifier(ReadingOrder(priority: 6))
    }

    /// Under the small cover, over the seek bar's top.
    private var paneTop: CGFloat {
        geo.landscape ? geo.rows.infoTop + SheetGeometry.infoHeight + Self.paneGap
            : geo.headCover.minY - geo.full.minY + SheetGeometry.headCoverSide + Self.paneGap
    }
    /// How far cover and title reach below the pane's top: far at their large place, not at all at the small one.
    private var headBelow: (large: CGFloat, small: CGFloat)? {
        geo.landscape ? nil : (geo.rows.infoTop + SheetGeometry.infoHeight - paneTop, 0)
    }
    /// The seen part of the pane: down to the seek bar, or (full-screen lyrics) down to the home indicator's gap.
    private func paneVisible(full: Bool) -> CGFloat {
        max(geo.full.height - (full ? PaneRun.fullBottom : geo.paneBottomInset) - paneTop, 0)
    }
    private var paneSize: PaneSize {
        PaneSize(height: geo.header ? geo.full.height - paneTop : max(paneVisible(full: true), paneVisible(full: false)), visible: paneVisible(full: fullShown))
    }
    /// Lyrics and queue run out above the seek bar.
    private var paneRun: PaneRun? {
        guard geo.header else { return nil }
        return PaneRun(seek: geo.rows.seekTop - paneTop, height: geo.full.height - paneTop, full: fullShown)
    }
    private var fullShown: Bool { sheet.showsFullLyrics(landscape: geo.landscape) }

    /// Where the line about a song that does not play ends: over the cover, above the title. Lower down it covered the play button.
    private var problemBottom: CGFloat { (geo.landscape ? geo.rows.actionsTop : geo.rows.infoTop) - Self.toastGap }

    /// What never moves: the header (iPad: the grabber), seek bar, transport and bottom row.
    private var base: some View {
        ZStack(alignment: .topLeading) {
            ZStack(alignment: .topLeading) {
                row(SeekRow(sheet: sheet, now: now), top: geo.rows.seekTop, height: SheetGeometry.seekHeight, priority: 4)
                row(transport, top: geo.rows.transportTop, height: SheetGeometry.transportHeight, priority: 3)
                row(bottomRow, top: geo.rows.actionsTop, height: geo.spacing.actions, priority: 1)
            }
            .frame(width: geo.column.width, height: geo.full.height, alignment: .topLeading)
            .padding(.leading, geo.column.minX)
            .opacity(fullShown ? 0 : 1)
            .allowsHitTesting(!fullShown)

            if geo.header {
                PlayerHeader(sheet: sheet, now: now, geo: geo, more: { menu = .more })
                    .frame(width: geo.full.width, height: PlayerHeader.height)
                    .modifier(ReadingOrder(priority: 7))
                    .offset(y: PlayerHeader.top)
            } else {
                // The grabber and its tap target: a tap closes, like Apple Music.
                Button { sheet.send(.close) } label: {
                    Capsule()
                        .fill(SwiftlyTokens.Colors.textSecondary.color.opacity(0.5))   // token-lint: allow template: grabber
                        .frame(width: Self.grabber.width, height: Self.grabber.height)
                        .padding(.top, Self.grabberTop)
                        .frame(maxWidth: .infinity, minHeight: SwiftlyTokens.Size.controlHeight, alignment: .top)
                        .contentShape(Rectangle())
                }
                .buttonStyle(Theme.PressButton())
                .accessibilityLabel(Text("Schließen"))
                .accessibilitySortPriority(7)
            }
        }
        .frame(width: geo.full.width, height: geo.full.height, alignment: .topLeading)
    }

    /// One row at its own top, as wide as the column.
    private func row<Content: View>(_ content: Content, top: CGFloat, height: CGFloat, priority: Double) -> some View {
        content
            .frame(width: geo.column.width, height: height)
            .modifier(ReadingOrder(priority: priority))
            .offset(y: top)
    }

    /// Shuffle, back, play or pause, forward, repeat: the Player's transport. While a song starts the app's ring stands in the middle.
    private var transport: some View {
        let waiting = now.phase == .loading
        return SwiftlyPlayerTransport(
            device: .phone, compact: false, gap: geo.header ? Self.phoneGap : nil, running: now.isPlaying, waiting: waiting,
            backSymbol: "backward.end.fill", backSeconds: 0, forwardSymbol: "forward.end.fill", forwardSeconds: 0,
            tickBack: 0, tickForward: 0,
            labels: (back: Text("Zurück"), playing: waiting ? Text("Lädt") : Text("Pause"),
                     paused: waiting ? Text("Lädt") : Text("Abspielen (Musik)"), forward: Text("Weiter")),
            ink: PlayerInk.white, icon: PlayerInk.icon,
            onBack: { now.previous() }, onToggle: { now.togglePlay() }, onForward: { now.next() })
            .environment(\.swiftlyPlayerSoftSwap, true)
            .overlay { if waiting { LoadingSpinner().scaleEffect(1.4).allowsHitTesting(false).accessibilityHidden(true) } }   // token-lint: allow ring as large as the glyph it replaces
            .frame(maxWidth: .infinity)
            .overlay { if geo.header { modes } }
    }

    /// Shuffle and repeat at the column's edges, in the accent while they are on.
    private var modes: some View {
        HStack(spacing: 0) {
            mode("shuffle", Text("Zufall"), on: now.shuffle, value: now.shuffle ? Text("An") : Text("Aus")) { now.toggleShuffle() }
            Spacer(minLength: 0)
            mode(now.repeatMode == .one ? "repeat.1" : "repeat", Text("Wiederholen"), on: now.repeatMode != .off,
                 value: now.repeatMode == .one ? Text("Eins") : now.repeatMode == .off ? Text("Aus") : Text("Alle")) { now.cycleRepeat() }
        }
        .padding(.horizontal, -Self.modeReach)
        .animation(SwiftlyMotion.animation(.toggle, reduceMotion: Theme.motionReduced), value: now.shuffle)
        .animation(SwiftlyMotion.animation(.toggle, reduceMotion: Theme.motionReduced), value: now.repeatMode)
    }

    private func mode(_ symbol: String, _ label: Text, on: Bool, value: Text, action: @escaping () -> Void) -> some View {
        Button(action: action) {
            Image(icon: symbol, size: Self.modeGlyph)
                .font(.app(size: Self.modeGlyph))
                .foregroundStyle(on ? Theme.accent : PlayerInk.quiet)
                .frame(width: SwiftlyTokens.Size.controlHeight, height: SwiftlyTokens.Size.controlHeight)
                .contentShape(Rectangle())
        }
        .buttonStyle(Theme.PressButton())
        .accessibilityLabel(label)
        .accessibilityValue(value)
        .accessibilityAddTraits(on ? .isSelected : [])
    }

    /// Lyrics, device, queue: a group, wider than back, play and forward above it. A second tap on an open pane leads back to the cover.
    private var bottomRow: some View {
        let step = geo.column.width * Self.placeStep
        let away = now.device
        return HStack(spacing: 0) {
            place("music.mic", Text("Songtext"), on: sheet.pane == .lyrics, width: step) { sheet.send(.pane(.lyrics)) }
            place(away?.icon ?? "iphone", Text("\(away?.label ?? UIDevice.current.localizedModel), Abspielen auf"), on: away != nil, width: step,
                  under: away?.label) { now.onDevices() }
                .accessibilityIdentifier("player-device")
            place("music.note.list", Text("Warteschlange"), on: sheet.pane == .queue, width: step) { sheet.send(.pane(.queue)) }
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .top)
        .dynamicTypeSize(...playerTextCap)
        .animation(SwiftlyMotion.animation(.toggle, reduceMotion: Theme.motionReduced), value: sheet.pane)
        .animation(SwiftlyMotion.animation(.toggle, reduceMotion: Theme.motionReduced), value: away)
    }

    /// One of the three: white, in the accent while it is on. The words' place under the device is always free, so nothing moves.
    private func place(_ symbol: String, _ label: Text, on: Bool, width: CGFloat, under: String? = nil, action: @escaping () -> Void) -> some View {
        let reach = SwiftlyTokens.Size.controlHeight
        return Button(action: action) {
            Image(icon: symbol, size: Self.modeGlyph)
                .font(.app(size: Self.modeGlyph))
                .frame(width: width, height: reach)
                .padding(.top, Self.placeMiddle - reach / 2)
                .frame(height: geo.spacing.actions, alignment: .top)
                .overlay(alignment: .top) {
                    if let under {
                        Text(verbatim: under)
                            .growing(12, .medium)   // token-lint: allow template: name of the device that plays
                            .lineLimit(1)
                            .frame(width: Self.placeName, height: 2 * (geo.spacing.actions - Self.placeNameMiddle))
                            .padding(.top, 2 * Self.placeNameMiddle - geo.spacing.actions)
                            .transition(.opacity)
                    }
                }
                .foregroundStyle(on ? Theme.accent : PlayerInk.white)
                .contentShape(Rectangle())
        }
        .buttonStyle(Theme.PressButton())
        .accessibilityLabel(label)
        .accessibilityAddTraits(on ? .isSelected : [])
    }

    /// Full-screen lyrics: a pull down on what stands around the text brings the small head back; the player stays
    /// (`MusicPlayerCover.mayClose`).
    private var leaveFull: some Gesture {
        DragGesture(minimumDistance: 12, coordinateSpace: .global)
            .onEnded { value in
                SwiftlyTouchTrace.note("Songtext klein: weg=\(value.translation.height) wurf=\(value.predictedEndTranslation.height) tempo=\(value.velocity.height)")
                // Where the finger would have thrown it, not a bare speed: a short flick reads anywhere from 250 to 900 pt/s.
                guard value.translation.height > 40 || value.predictedEndTranslation.height > 90,   // token-lint: allow swipe threshold, or a flick
                      value.translation.height > abs(value.translation.width) else { return }
                withAnimation(Motion.change) { lyricsFull = false }
            }
    }
}

/// VoiceOver reads the player from top to bottom, whatever the drawing order (higher first).
private struct ReadingOrder: ViewModifier {
    let priority: Double

    func body(content: Content) -> some View {
        // Only the order, no container: a container took every touch of VoiceOver in its whole area, the pane's reaches over the
        // seek bar and the transport, and nothing under it could be reached (`testRowsAreReachable`).
        content.accessibilitySortPriority(priority)
    }
}

/// **The core's sentence when a song does not play** (or a heart was refused): a quiet capsule between transport and bottom
/// row. A failure stays until something plays again (the play button tries once more); a mere notice goes by itself.
private struct ProblemLine: View {
    let now: NowPlayingSource
    let rise: CGFloat

    var body: some View {
        ZStack(alignment: .bottom) {
            if let problem = now.problem {
                SwiftlyToast(text: problem, placement: .bottom, close: now.phase == .failed ? nil : { now.onProblemSeen() })
                    .transition(Theme.motionReduced ? .opacity : .opacity.combined(with: .offset(y: rise)))
                    .accessibilityIdentifier("player-problem")
            }
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .bottom)
        .environment(\.swiftlyToastLook, MusicPartsA.toastLook)
        .animation(SwiftlyMotion.animation(.standard, reduceMotion: Theme.motionReduced), value: now.problem)
        .allowsHitTesting(false)
        .knocksAtServer(while: now.awaitsServer) { ServerReturn.shared.happened(); return false }
    }
}

/// **The seek row**: the Player's time bar and the two times under it. The only part of the sheet that reads the position,
/// so the clock (ten ticks a second) re-runs this and nothing else; while the sheet is not on stage it reads nothing.
private struct SeekRow: View {
    let sheet: SheetState
    let now: NowPlayingSource
    /// The song that was playing when the finger took the bar.
    @State private var grabbed: String?

    private static let timesTop: CGFloat = 32   // token-lint: allow template: bar's touch row to the times

    var body: some View {
        let _ = SheetProbe.body("SeekRow")
        let live = sheet.stage
        let position = live ? now.position : 0
        // A length nobody told yet: an empty bar that takes no touch, and no time left.
        let known = live && now.duration > 0
        let duration = known ? now.duration : 1
        ZStack(alignment: .top) {
            SwiftlyPlayerScrubber(position: known ? Binding(get: { now.position }, set: { move(to: $0, of: duration) }) : .constant(0),
                                  duration: duration, notches: [], hitTop: 0, label: Text("Abspielstelle"),
                                  spokenValue: String(localized: "\(TimeSlider.spoken(position)) von \(TimeSlider.spoken(duration))"),
                                  pieces: { _ in [SwiftlyPlayerPiece(from: 0, until: 1)] }, snap: { _, _ in nil },
                                  onActive: { held in
                                      now.scrubbing = held
                                      if held { grabbed = now.id; SwiftlyDragHaptics.shared.tap(.light); SwiftlyDragHaptics.shared.prepare(.medium); return }
                                      if grabbed != nil { SwiftlyDragHaptics.shared.tap(.medium) }   // the finger let go; VoiceOver has none
                                      // The next song began under the finger: its place meant the old one. VoiceOver seeks without a grab.
                                      if grabbed == nil || grabbed == now.id { now.onSeek(now.position) }
                                      grabbed = nil
                                  }, device: .phone)
                .allowsHitTesting(known)
            HStack {
                Text(verbatim: PlayerClock.text(position))
                Spacer()
                Text(verbatim: "−" + PlayerClock.text(max(duration - position, 0)))   // a minus sign, not a hyphen
                    .opacity(known || !live ? 1 : 0)
            }
            .growing(13, .semibold)   // token-lint: allow template: times
            .monospacedDigit()
            .foregroundStyle(PlayerInk.quiet)
            .padding(.top, Self.timesTop)
            .dynamicTypeSize(...playerTextCap)
            .accessibilityHidden(true)   // the bar already reads position and length
            .allowsHitTesting(false)
        }
        // The row can go away mid-drag (the sheet closes, the page changes): the drag's end never arrives, so let go here.
        .onDisappear { if now.scrubbing { now.scrubbing = false } }
    }

    /// The finger moves the place; the start and the end of the song are felt once each time they are reached.
    private func move(to place: TimeInterval, of duration: TimeInterval) {
        let ends = place <= 0 || place >= duration, before = now.position <= 0 || now.position >= duration
        if now.scrubbing, ends, !before { SwiftlyDragHaptics.shared.tap(.light) }
        now.position = place
    }
}
