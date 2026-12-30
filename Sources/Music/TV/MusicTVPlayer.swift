import SwiftUI
import SwiftlyDesign
import SwiftlyMusicCore

/// **The big player on Apple TV**: the cover in the middle, below it the time bar and one row, in the iPhone's order: the song with
/// its plus, the free glyphs, the glass group. Lyrics or queue move only the cover to the left; a second press brings it back.
/// After a while without the remote the controls go and only cover, name and words stay. Menu on the remote closes one thing at a
/// time: the marker, lyrics or queue, the controls, the player.
///
/// **It opens out of the pill**: the small cover there is the big one here, and what stands around it comes once it is there.
struct MusicTVPlayer: View {
    let playing: PlayerNowPlaying
    let door: MusicTVDoor
    /// Closes the player and opens a page.
    let push: (MusicRoute) -> Void
    @Environment(\.scenePhase) private var scenePhase
    @State private var shown = false

    var body: some View {
        ZStack {
            Theme.reason.ignoresSafeArea().opacity(shown ? 1 : 0)
                .animation(Theme.motion(SwiftlyMotion.backdrop), value: shown)
            if let now = playing.source { MusicTVPlayerStage(now: now, door: door, shown: shown, push: push) }
        }
        .onAppear { shown = door.isOpen }
        .onChange(of: door.isOpen) { _, open in shown = open }
        .overlay(alignment: .top) { MusicTVNotice(playing: playing, top: MusicTVSpec.playerNoticeTop).opacity(door.isOpen ? 1 : 0) }
        .background { MusicTVPlaylistPick(model: AppCore.shared.session.playlistEditModel(), front: door.isOpen) }
        .onExitCommand {
            BackWatch.answered()
            door.isOpen = false
        }
        .onChange(of: playing.source == nil) { _, gone in if gone { door.isOpen = false } }
        // The position runs only while this page stands and the app is in front.
        .task(id: scenePhase == .active) {
            guard scenePhase == .active else { return }
            await playing.clock()
        }
    }
}

/// Menu on the remote, also while the player opens or closes: nothing has the focus for a moment then, and the system would take
/// the press as "leave the app". What stands over the player closes by itself.
private struct MusicTVBack: ViewModifier {
    let door: MusicTVDoor
    let covered: Bool
    let back: () -> Void

    func body(content: Content) -> some View {
        content
            .onExitCommand {
                BackWatch.answered()
                back()
            }
            .onChange(of: covered, initial: true) { _, covered in
                if covered { BackWatch.disarm() } else { BackWatch.arm { if door.isOpen { back() } } }
            }
            .onDisappear { BackWatch.disarm() }
    }
}

private struct MusicTVPlayerStage: View {
    let now: NowPlayingSource
    let door: MusicTVDoor
    /// It stands, or is on its way there; `false`: on its way back into the pill.
    let shown: Bool
    let push: (MusicRoute) -> Void

    enum Place: Hashable {
        case bar
        case shuffle, previous, play, next, again
        case title, artist, plus, lyrics, device, queue, retry
        case row(UInt64), line(Int)
        /// The whole screen while nobody touches the remote: the next move brings the buttons back.
        case rest
    }

    private enum Side { case lyrics, queue }
    private enum Words { case none, some, failed }
    /// The menu and what stands behind its rows. Menu on the remote leads back to the rows first.
    private enum Panel { case more, sleep, devices, equalizer, takeOver }

    @FocusState private var focus: Place?
    @State private var last = Place.play
    @State private var seek = MusicTVSeek()
    /// What the person chose to stand beside the cover; `nil`: the cover alone, in the middle.
    #if DEBUG
    /// A scripted run looks at the queue or the lyrics (`-MusicProofSheet queue|lyrics`).
    @State private var side: Side? = ["queue": Side.queue, "lyrics": .lyrics][UserDefaults.standard.string(forKey: "MusicProofSheet") ?? ""]
    #else
    @State private var side: Side?
    #endif
    /// Whether the song has lyrics; a song whose answer is still out keeps the last one's, so nothing flickers. The first one
    /// counts as having some until its answer says otherwise.
    @State private var words = Words.some
    /// The answer is out for longer than a moment: bars stand where the lines will be.
    @State private var waits = false
    @State private var resting = false
    /// Counts what the person does; each one starts the waiting time anew.
    @State private var touches = 0
    @State private var menuOpen = false
    @State private var panel = Panel.more
    /// The list the menu began with: Menu on the remote closes it there.
    @State private var root = Panel.more
    /// The row that led to the list behind it, so the way back ends on it.
    @State private var row: Int?
    /// What the chosen row does once the menu has gone.
    @State private var next: (() -> Void)?

    private var missing: Bool { now.cover == nil && !now.coverPending }

    var body: some View {
        ZStack(alignment: .topLeading) {
            MusicTVGround(wash: now.wash, missing: missing, shade: MusicTVSpec.playerShade)
                .opacity(shown ? 1 : 0)
                .animation(Theme.motion(SwiftlyMotion.backdrop), value: shown)
            cover
            ZStack(alignment: .topLeading) {
                besides
                song
                controls
                    .opacity(resting ? 0 : 1)
                    .disabled(resting)
                    .accessibilityHidden(resting)
                if resting { rest }
            }
            // Never quite nothing: what is invisible cannot take the focus, and the remote does not wait for the cover.
            .opacity(shown ? 1 : MusicTVSpec.firstLight)
            .animation(shown ? Theme.motion(SwiftlyMotion.standard).delay(MusicTVSpec.contentAfter) : Theme.motion(SwiftlyMotion.controlsFade), value: shown)
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
        .ignoresSafeArea()
        .animation(Theme.motion(SwiftlyMotion.animation(.controlsFade)), value: resting)
        .animation(Theme.motion(SwiftlyMotion.standard), value: side)
        .defaultFocus($focus, resting ? .rest : last, priority: .userInitiated)
        .onChange(of: focus) { _, place in
            guard let place, place != .rest else { return }
            last = place
            touches += 1
        }
        // It comes over a page whose pill held the focus.
        .onAppear {
            Task { @MainActor in await swiftlyTakeFocus(free: { focus == nil && !resting && !menuOpen }) { focus = last } }
        }
        .onChange(of: now.isPlaying) { _, _ in wake() }
        .onChange(of: now.id) { _, _ in
            // The row or line the focus stood on is gone with the song.
            switch last { case .row, .line, .retry: last = .queue; default: break }
            Task { @MainActor in await swiftlyTakeFocus(free: { focus == nil && !resting && !menuOpen }) { focus = last } }
        }
        .modifier(MusicTVBack(door: door, covered: covered, back: back))
        // Opened again while it was still on its way out: with its buttons, as every time.
        .onChange(of: shown) { _, open in if open { wake() } }
        // Play/pause drops the marker first too.
        .musicTVPlayKey(seek.marker != nil) { seek.playPause() }
        .tvFocusGuard("player", key: now.id)
        .onChange(of: now.lyrics.state, initial: true) { _, state in adopt(state) }
        .task(id: Waiting(touches: touches, playing: now.isPlaying, busy: covered || seek.marker != nil, resting: resting)) { await wait() }
        .task(id: LyricsOut(song: now.id, out: now.lyrics.state == .loading)) { await waitForLyrics() }
        .onChange(of: waits) { _, now in
            // The lines of the last song stood until now and may have held the focus.
            guard now else { return }
            if case .line = last { last = .queue }
            Task { @MainActor in await swiftlyTakeFocus(free: { focus == nil && !resting && !menuOpen }) { focus = last } }
        }
        .background { Color.clear.musicTVCover(opened: $menuOpen, gone: runNext) { menuContent } }
    }

    // MARK: Rest

    /// The menu or "Zu Playlist hinzufügen" stands over the player.
    private var covered: Bool { menuOpen || AppCore.shared.session.playlistEditModel().view.screen != .closed }

    private struct Waiting: Equatable {
        let touches: Int
        let playing: Bool
        let busy: Bool
        let resting: Bool
    }

    /// Paused, in a menu, while a place is looked for or with VoiceOver the buttons stay.
    private func wait() async {
        #if DEBUG
        // A scripted run looks at the player with its buttons (`-MusicProofKeys 1`).
        if UserDefaults.standard.bool(forKey: "MusicProofKeys") { return }
        #endif
        guard now.isPlaying, !covered, seek.marker == nil, !resting, !UIAccessibility.isVoiceOverRunning else { return }
        guard (try? await Task.sleep(for: MusicTVSpec.restAfter)) != nil else { return }
        hide()
    }

    /// Menu on the remote: one thing at a time. With VoiceOver the buttons never go, so there is no step for them.
    private func back() {
        if seek.marker != nil {
            seek.discard()
        } else if let open = side {
            side = nil
            // The row or line the focus stood on goes with it.
            let place = open == .queue ? Place.queue : .lyrics
            switch last { case .row, .line, .retry: last = place; default: break }
            switch focus { case .row, .line, .retry: focus = place; default: break }
            touches += 1
        } else if !resting, !UIAccessibility.isVoiceOverRunning {
            hide()
        } else {
            door.isOpen = false
        }
    }

    private func hide() {
        resting = true
        // A task of its own: this one ends with the change of `resting`.
        Task { @MainActor in await swiftlyTakeFocus(free: { resting && focus != .rest }) { focus = .rest } }
    }

    private func wake() {
        touches += 1
        guard resting else { return }
        resting = false
        let place = last
        Task { @MainActor in await swiftlyTakeFocus(free: { !resting && (focus == nil || focus == .rest) }) { focus = place } }
    }

    @ViewBuilder private var rest: some View {
        // Holds the focus so the remote still has someone to talk to.
        Button(action: wake) { Color.clear.contentShape(Rectangle()) }
            .buttonStyle(.bare)
            .focused($focus, equals: .rest)
            .onMoveCommand { _ in wake() }
            .accessibilityHidden(true)
        // Beside the open queue the line would say the same twice.
        if side != .queue, let next = now.queue.rows.first(where: { $0.place == .upcoming }) {
            // On one line with the artist at the left: the same two lines stand here unseen and give the height.
            HStack(alignment: .lastTextBaseline, spacing: 0) {
                VStack(alignment: .leading, spacing: 0) {
                    Text(verbatim: " ").font(MusicTVType.playerTitle)
                    Text(verbatim: " ").font(MusicTVType.playerArtist)
                }
                .hidden()
                Text(verbatim: [String(localized: "Als Nächstes (Warteschlange)"), next.title, next.artist].compactMap { $0 }.joined(separator: " · "))
                    .font(MusicTVType.meta)
                    .foregroundStyle(SwiftlyTokens.Colors.textOnGlass.color)
                    .opacity(MusicTVSpec.onGroundQuiet)
                    .lineLimit(1)
                    .frame(maxWidth: .infinity, alignment: .trailing)
            }
            .frame(width: MusicTVSpec.besideWidth)
            .padding(.leading, MusicTVSpec.besideLeading)
            .padding(.top, MusicTVSpec.songNameTop)
            .transition(.opacity)
        }
    }

    // MARK: Beside the sleeve

    private struct LyricsOut: Equatable {
        let song: String
        let out: Bool
    }

    /// A quick answer shows no bars; bars that are there stay long enough to be seen.
    private func waitForLyrics() async {
        if now.lyrics.state == .loading {
            // Where the last song had none the queue stands on until the answer; a retry shows its ring on the button.
            guard !waits, words == .some, (try? await Task.sleep(for: MusicTVSpec.placeholderAfter)) != nil else { return }
            waits = true
        } else if waits {
            if words == .some { try? await Task.sleep(for: MusicTVSpec.placeholderAtLeast) }
            guard !Task.isCancelled else { return }
            waits = false
        }
    }

    private func adopt(_ state: LyricsState) {
        switch state {
        case .loading: return
        case .synced, .plain:
            words = .some
            // "Erneut versuchen" is gone with its reason.
            if focus == .retry { focus = .lyrics }
            if last == .retry { last = .lyrics }
        case .failed:
            words = .failed
            if case .line = focus { focus = .lyrics }
            if case .line = last { last = .lyrics }
        case .disabled, .missing:
            words = .none
            // The lines and "Erneut versuchen" are gone: the focus must not go with them.
            switch focus { case .line, .retry: focus = .lyrics; default: break }
            switch last { case .line, .retry: last = .lyrics; default: break }
        }
    }

    /// It comes once the cover has made room, and goes before the cover comes back.
    @ViewBuilder private var besides: some View {
        if let side {
            ZStack(alignment: .topLeading) { beside(side) }
                .id(side)
                .transition(Self.arrives)
        }
    }

    private static var arrives: AnyTransition {
        let comes = Theme.motionReduced ? AnyTransition.opacity : .opacity.combined(with: .offset(x: MusicTVSpec.besideTravel))
        return .asymmetric(insertion: comes.animation(Theme.motion(SwiftlyMotion.standard).delay(MusicTVSpec.besideAfter)),
                           removal: .opacity.animation(Theme.motion(SwiftlyMotion.controlsFade)))
    }

    @ViewBuilder private func beside(_ side: Side) -> some View {
        switch side {
        case .lyrics where words == .none:
            MusicTVBesideLine(text: Text("Kein Songtext"), top: MusicTVSpec.noWordsTop,
                              line: now.lyrics.state == .disabled ? Text("Songtexte sind in den Einstellungen ausgeschaltet.") : Text("Zu diesem Song gibt es keinen Text."))
                .transition(.opacity)
        case .lyrics where words == .failed:
            noWords.transition(.opacity)
        case .lyrics where waits:
            MusicTVLyricsPlaceholder().transition(.opacity)
        case .lyrics:
            // Two sizes, two layouts: they cross-fade instead of growing line by line.
            MusicTVLyrics(now: now, resting: resting, focus: $focus, line: Place.line)
                .id(resting)
                .transition(.opacity)
        case .queue:
            MusicTVQueue(now: now, resting: resting, focus: $focus, row: Place.row)
                .disabled(resting)
                .transition(.opacity)
        }
    }

    /// The lyrics did not come: another try, with the focus on it.
    private var noWords: some View {
        VStack(spacing: SwiftlyTokens.TV.Spacing.lg) {
            MusicTVBesideLine(text: Text("Text nicht geladen"), top: MusicTVSpec.noWordsTop)
            Button { act { now.onRetryLyrics() } } label: { Text("Erneut versuchen") }
                .buttonStyle(.secondary(size: .large, loading: now.lyrics.state == .loading))
                .focused($focus, equals: .retry)
                .frame(width: MusicTVSpec.noWordsButton)
                .frame(width: MusicTVSpec.besideWidth)
                .focusSection()
                .padding(.leading, MusicTVSpec.besideLeading)
        }
        .task { await swiftlyTakeFocus(free: { focus == nil || focus == .lyrics }) { focus = .retry } }
    }

    // MARK: Buttons

    private var controls: some View {
        ZStack(alignment: .topLeading) {
            MusicTVTimeBar(now: now, seek: seek, focused: focus == .bar)
            MusicTVTimeField(now: now, seek: seek, focused: focus == .bar)
                .focused($focus, equals: .bar)
                .padding(.leading, Theme.edgePage)
                .padding(.top, MusicTVSpec.barTop - (MusicTVSpec.barField - SwiftlyTokens.TV.Size.trackTv) / 2)
            transport
                .frame(width: Theme.screenWidth)
                .padding(.top, MusicTVSpec.signMiddle - MusicTVSpec.signBox / 2)
            group
                .frame(width: Theme.screenWidth - Theme.edgePage, alignment: .trailing)
                .padding(.top, MusicTVSpec.groupTop)
        }
    }

    /// The song at the bottom left with its plus. The title opens what can be done with it, the artist opens the artist. The words
    /// stay while the controls are gone.
    private var song: some View {
        HStack(spacing: MusicTVSpec.songNameToPlus) {
            VStack(alignment: .leading, spacing: 0) {
                Button { act { open(.more) } } label: { Text(verbatim: now.title).font(MusicTVType.playerTitle) }
                    .buttonStyle(MusicTVNameStyle(beside: inSong))
                    .focused($focus, equals: .title)
                    .accessibilityHint(Text("Mehr"))
                    .disabled(resting)
                if let artist = artists.first {
                    Button { act { push(.artist(id: artist.id)) } } label: { Text(verbatim: now.artist).font(MusicTVType.playerArtist) }
                        .buttonStyle(MusicTVNameStyle(beside: inSong, rest: MusicTVSpec.onGroundQuiet))
                        .focused($focus, equals: .artist)
                        .accessibilityHint(Text("Zum Künstler"))
                        .disabled(resting)
                } else {
                    Text(verbatim: now.artist).font(MusicTVType.playerArtist).opacity(MusicTVSpec.onGroundQuiet)
                }
            }
            .foregroundStyle(SwiftlyTokens.Colors.textOnGlass.color)
            .lineLimit(1)
            // As wide as its words, so the plus stands right beside them; the row's own width cuts a long title.
            .fixedSize(horizontal: false, vertical: true)
            Button { act { now.toggleFavorite() } } label: { MusicTVPlusGlyph(on: now.isFavorite) }
                .buttonStyle(MusicTVSignStyle(width: MusicTVSpec.signPlus, beside: inSong))
                .focused($focus, equals: .plus)
                .accessibilityLabel(now.isFavorite ? Text("In Lieblingssongs") : Text("Zu Lieblingssongs hinzufügen"))
                .accessibilityAddTraits(now.isFavorite ? .isSelected : [])
                .opacity(resting ? 0 : 1)
                .disabled(resting)
                .accessibilityHidden(resting)
            Spacer(minLength: 0)
        }
        .frame(width: MusicTVSpec.songNameWidth + MusicTVSpec.songNameToPlus + MusicTVSpec.signPlus, alignment: .leading)
        .focusSection()
        .padding(.leading, Theme.edgePage)
        .padding(.top, MusicTVSpec.songNameTop)
    }

    /// The artists of the song that have a page.
    private var artists: [(id: String, name: String?)] {
        let named = now.artists.compactMap { one in one.id.map { (id: $0, name: Optional(one.name)) } }
        return named.isEmpty ? now.artistId.map { [(id: $0, name: nil)] } ?? [] : named
    }

    /// The cover: large in the middle, or a little smaller at the left with something beside it; before and after that the small
    /// one of the pill. With less motion it only fades, from the one place into the other too.
    @ViewBuilder private var cover: some View {
        if Theme.motionReduced {
            ZStack(alignment: .topLeading) {
                sleeve(alone: true).opacity(side == nil ? 1 : 0)
                sleeve(alone: false).opacity(side == nil ? 0 : 1)
            }
            .animation(Theme.motion(SwiftlyMotion.backdrop), value: side == nil)
        } else {
            sleeve(alone: side == nil)
        }
    }

    private func sleeve(alone: Bool) -> some View {
        let edge = alone ? MusicTVSpec.cover : MusicTVSpec.coverBeside
        let left = alone ? (Theme.screenWidth - edge) / 2 : Theme.edgePage
        let top = alone ? MusicTVSpec.coverTop : MusicTVSpec.coverBesideTop
        let pill = shown || Theme.motionReduced ? nil : door.pill
        let small = pill.map { $0.width / edge } ?? 1
        return MusicTVBigCover(cover: now.coverValue.image, missing: missing, corner: pill == nil ? MusicTVSpec.sleeveCorner : SwiftlyTVLook.nowCoverRadius / small)
            .frame(width: edge, height: edge)
            .scaleEffect(small, anchor: .topLeading)
            .offset(x: pill.map { $0.minX - left } ?? 0, y: pill.map { $0.minY - top } ?? 0)
            .opacity(shown || pill != nil ? 1 : 0)
            .padding(.leading, left)
            .padding(.top, top)
            .animation(Theme.motion(SwiftlyMotion.backdrop), value: alone)
            .animation(Theme.motion(SwiftlyMotion.backdrop), value: shown)
    }

    private var inSong: Bool {
        switch focus { case .title, .artist, .plus: true; default: false }
    }

    private var inTransport: Bool {
        switch focus { case .shuffle, .previous, .play, .next, .again: true; default: false }
    }

    private var inGroup: Bool {
        switch focus { case .lyrics, .device, .queue: true; default: false }
    }

    private var transport: some View {
        let near = MusicTVSpec.signModeOff - MusicTVSpec.signSkipOff - MusicTVSpec.signBox
        let wide = MusicTVSpec.signSkipOff - MusicTVSpec.signBox
        return HStack(spacing: wide) {
            HStack(spacing: near) {
                mode("shuffle", Text("Zufall"), on: now.shuffle) { now.toggleShuffle() }.focused($focus, equals: .shuffle)
                sign("backward.end.fill", Text("Vorheriger Titel")) { now.previous() }.focused($focus, equals: .previous)
            }
            Button { act { now.togglePlay() } } label: {
                MusicTVPlayGlyph(playing: now.isPlaying)
                    .opacity(now.phase == .loading ? 0 : 1)
                    .overlay { if now.phase == .loading { SwiftlySpinner(color: SwiftlyTokens.Colors.textOnGlass.color, diameter: MusicTVSpec.signSkip) } }
            }
            .buttonStyle(MusicTVSignStyle(width: MusicTVSpec.signBox, beside: inTransport))
            .accessibilityLabel(now.isPlaying ? Text("Pause") : Text("Abspielen"))
            .focused($focus, equals: .play)
            HStack(spacing: near) {
                sign("forward.end.fill", Text("Nächster Titel")) { now.next() }.focused($focus, equals: .next)
                mode(now.repeatMode == .one ? "repeat.1" : "repeat", Text("Wiederholen"), on: now.repeatMode != .off) { now.cycleRepeat() }
                    .accessibilityValue(now.repeatMode == .one ? Text("Eins") : now.repeatMode == .off ? Text("Aus") : Text("Alle"))
                    .focused($focus, equals: .again)
            }
        }
        .focusSection()
    }

    private func sign(_ symbol: String, _ label: Text, perform: @escaping () -> Void) -> some View {
        Button { act(perform) } label: { MusicTVSignGlyph(symbol: symbol, size: MusicTVSpec.signSkip) }
            .buttonStyle(MusicTVSignStyle(width: MusicTVSpec.signBox, beside: inTransport))
            .accessibilityLabel(label)
    }

    private func mode(_ symbol: String, _ label: Text, on: Bool, perform: @escaping () -> Void) -> some View {
        Button { act(perform) } label: { MusicTVSignGlyph(symbol: symbol, size: MusicTVSpec.signMode, on: on) }
            .buttonStyle(MusicTVSignStyle(width: MusicTVSpec.signBox, beside: inTransport, rest: on ? 1 : MusicTVSpec.signModeRest))
            .accessibilityLabel(label)
            .accessibilityAddTraits(on ? .isSelected : [])
    }

    /// Lyrics, device and queue on one light glass. What is open is in the accent.
    private var group: some View {
        HStack(spacing: 0) {
            part("music.mic", Text("Songtext"), on: side == .lyrics) { act(showLyrics) }.focused($focus, equals: .lyrics)
            if connect != nil {
                part(now.device?.icon ?? "tv", Text("\(now.device?.label ?? MusicTVDevices.here), Abspielen auf"), on: now.device != nil) { open(.devices) }
                    .focused($focus, equals: .device)
            }
            part("music.note.list", Text("Warteschlange"), on: side == .queue) { act { side = side == .queue ? nil : .queue } }.focused($focus, equals: .queue)
        }
        .frame(height: MusicTVSpec.groupHeight)
        .swiftlyCoverGlass(in: Capsule())
        .focusSection()
    }

    private func part(_ symbol: String, _ label: Text, on: Bool, perform: @escaping () -> Void) -> some View {
        Button(action: perform) { MusicTVSignGlyph(symbol: symbol, size: MusicTVSpec.groupGlyph, on: on) }
            .buttonStyle(MusicTVSignStyle(width: MusicTVSpec.groupStep, height: MusicTVSpec.groupHeight, beside: inGroup))
            .accessibilityLabel(label)
            .accessibilityAddTraits(on ? .isSelected : [])
    }

    private func showLyrics() {
        guard side != .lyrics else { side = nil; return }
        side = .lyrics
        // Without a text the song is asked again: one may have come since.
        if words != .some { now.onRetryLyrics() }
    }

    private func open(_ list: Panel) {
        panel = list
        root = list
        row = nil
        menuOpen = true
    }

    private func act(_ perform: () -> Void) {
        touches += 1
        perform()
    }

    // MARK: Menu

    @ViewBuilder private var menuContent: some View {
        if panel == .takeOver, let connect {
            MusicTVTakeOver(connect: connect) { menuOpen = false }
        } else {
            // One surface for all lists: only its rows and its height change.
            MusicTVPanel(place: root == .devices ? .overBar : .overSong, width: MusicTVSpec.menuWidth) {
                switch panel {
                // The time left of the sleep timer runs while the menu stands.
                case .more, .takeOver:
                    TimelineView(.periodic(from: .now, by: 1)) { _ in MusicTVMenuList(rows: moreRows, start: row, choose: choose) }
                case .sleep:
                    TimelineView(.periodic(from: .now, by: 1)) { _ in MusicTVMenuList(rows: sleepRows, choose: choose) }
                case .equalizer:
                    MusicTVMenuList(rows: equalizerRows, choose: choose)
                case .devices:
                    if let connect {
                        MusicTVDevices(connect: connect, session: AppCore.shared.session, takeOver: { panel = .takeOver }, close: { menuOpen = false })
                    }
                }
            }
            .onExitCommand(perform: panel == root ? nil : { panel = root })
        }
    }

    private var connect: ConnectModel? { AppCore.shared.session.connect }

    /// A row that leads on keeps the menu; any other closes it first and acts once it has gone.
    private func choose(_ at: Int, _ chosen: MusicTVMenuRow) {
        if chosen.stays {
            row = at
            chosen.perform()
        } else {
            next = chosen.perform
            menuOpen = false
        }
    }

    private func runNext() {
        let run = next
        next = nil
        run?()
    }

    /// A line that leads nowhere is not there.
    private var moreRows: [MusicTVMenuRow] {
        let session = AppCore.shared.session
        var rows: [MusicTVMenuRow] = []
        if !now.id.isEmpty {
            let id = now.id
            rows.append(MusicTVMenuRow(symbol: "plus", title: Text("Zu Playlist hinzufügen")) { session.playlistEditModel().openAdd(.songs(ids: [id])) })
        }
        if let mix = now.onSongMix() { rows.append(MusicTVMenuRow(symbol: "shuffle", title: Text("Mix zu diesem Song"), perform: mix)) }
        if let album = now.albumId { rows.append(MusicTVMenuRow(symbol: "square.stack", title: Text("Zum Album")) { push(.album(id: album)) }) }
        for artist in artists {
            rows.append(MusicTVMenuRow(symbol: "person", title: artist.name.map { Text("Zu \($0)") } ?? Text("Zum Künstler")) { push(.artist(id: artist.id)) })
        }
        if let sleep = now.sleepMenu() {
            rows.append(MusicTVMenuRow(symbol: "moon", title: Text("Einschlaf-Timer"),
                                       value: (left ?? sleep.options.first(where: \.selected)?.label).map { Text(verbatim: $0) }, stays: true) { panel = .sleep })
        }
        rows.append(MusicTVMenuRow(symbol: "slider.horizontal.3", title: Text("Equalizer"),
                                   value: Text(verbatim: MusicSettingsWords.preset(session.settings.part.eqPreset)), stays: true) { panel = .equalizer })
        return rows
    }

    /// "noch 28:41" while the sleep timer counts.
    private var left: String? {
        now.sleep.endsAt.map { String(localized: "noch \(PlayerClock.text(($0 - now.monoNow()).rounded(.up)))") }
    }

    private var sleepRows: [MusicTVMenuRow] {
        let _ = now.sleep   // the chosen line follows the core's part
        return (now.sleepMenu()?.options ?? []).map { option in
            MusicTVMenuRow(symbol: nil, title: Text(verbatim: option.label), value: option.selected ? left.map { Text(verbatim: $0) } : nil,
                           selected: option.selected) { now.onSleep(option.choice) }
        }
    }

    private var equalizerRows: [MusicTVMenuRow] {
        let settings = AppCore.shared.session.settings
        // The own curve is set on the iPhone; here it can only be kept.
        return settings.eqPresets.filter { $0 != .custom || settings.part.eqPreset == .custom }.map { preset in
            MusicTVMenuRow(symbol: nil, title: Text(verbatim: MusicSettingsWords.preset(preset)), selected: settings.part.eqPreset == preset) {
                settings.setEqPreset(preset)
            }
        }
    }
}

// MARK: - The free glyphs

/// One glyph of the player: white, or the accent while it is on. No disc and no glass of its own.
private struct MusicTVSignGlyph: View {
    let symbol: String
    let size: CGFloat
    var on = false

    var body: some View {
        // Two layers as in the heart: with one picture as the whole label the button lost its name while it had the focus.
        ZStack {
            Image(icon: symbol, size: size)
            Image(icon: symbol, size: size).opacity(0)
        }
        .font(.app(size: size))
        .foregroundStyle(on ? Theme.accent : SwiftlyTokens.Colors.textOnGlass.color)
        .animation(SwiftlyMotion.animation(.toggle, reduceMotion: Theme.motionReduced), value: on)
    }
}

/// The plus beside the song; a tick in the accent once it is among the Lieblingssongs, as on the iPhone.
private struct MusicTVPlusGlyph: View {
    let on: Bool

    var body: some View {
        let size = MusicTVSpec.signPlus
        ZStack {
            Image(icon: "plus", size: size).font(.app(size: size))
                .foregroundStyle(SwiftlyTokens.Colors.textOnGlass.color)
                .opacity(on ? 0 : 1)
            Image(icon: "checkmark", size: size * 0.6)   // token-lint: allow the iPhone's tick inside its disc
                .font(.app(size: size * 0.6, weight: .bold))   // token-lint: allow the iPhone's tick inside its disc
                .foregroundStyle(SwiftlyTokens.Colors.textOnAccent.color)
                .frame(width: size, height: size)
                .background(Theme.accent, in: Circle())
                .opacity(on ? 1 : 0)
        }
        .animation(SwiftlyMotion.animation(.toggle, reduceMotion: Theme.motionReduced), value: on)
    }
}

/// **The focus of a free glyph is the glyph itself**: larger and at full strength while the others of its row step back. Without
/// the focus in the row all of them stand at theirs.
private struct MusicTVSignStyle: ButtonStyle {  // lint-components: allow tv focus style, package tv mode pending
    let width: CGFloat
    var height = MusicTVSpec.signBox
    /// The focus is somewhere in this row.
    var beside = false
    /// What it has at rest.
    var rest = 1.0

    func makeBody(configuration: Configuration) -> some View { Face(configuration: configuration, style: self) }

    private struct Face: View {
        let configuration: ButtonStyleConfiguration
        let style: MusicTVSignStyle
        @Environment(\.isFocused) private var focused

        var body: some View {
            configuration.label
                .opacity(focused ? 1 : style.rest * (style.beside ? MusicTVSpec.signBeside : 1))
                .scaleEffect((focused ? MusicTVSpec.signFocus : 1) * (configuration.isPressed ? TVSpec.pressScale : 1))
                .frame(width: style.width, height: style.height)
                .contentShape(Rectangle())
                .animation(Theme.focusAnimation, value: focused)
                .animation(Theme.focusAnimation, value: style.beside)
                .animation(Theme.pressCurve(configuration.isPressed), value: configuration.isPressed)
        }
    }
}

/// **The song's words as buttons**: the focused one grows a little and stands at full strength while the rest of its row steps
/// back, as with the free glyphs.
private struct MusicTVNameStyle: ButtonStyle {  // lint-components: allow tv focus style, package tv mode pending
    var beside = false
    var rest = 1.0

    func makeBody(configuration: Configuration) -> some View { Face(configuration: configuration, style: self) }

    private struct Face: View {
        let configuration: ButtonStyleConfiguration
        let style: MusicTVNameStyle
        @Environment(\.isFocused) private var focused

        var body: some View {
            configuration.label
                .opacity(focused ? 1 : style.beside ? MusicTVSpec.signBeside : style.rest)
                .scaleEffect((focused ? MusicTVSpec.songGrow : 1) * (configuration.isPressed ? TVSpec.pressScale : 1), anchor: .leading)
                .contentShape(Rectangle())
                .animation(Theme.focusAnimation, value: focused)
                .animation(Theme.focusAnimation, value: style.beside)
                .animation(Theme.pressCurve(configuration.isPressed), value: configuration.isPressed)
        }
    }
}
