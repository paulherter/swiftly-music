import SwiftUI
import SwiftlyDesign
import SwiftlyMusicCore

/// **A playlist, Lieblingssongs, a mix, an artist's Top-Songs**: built as the album, the songs with their covers. The left
/// column stands from the first frame, so the focus is on Play before the songs arrive.
struct MusicTVTracks: View {
    enum Source: Equatable {
        /// `nil`: Lieblingssongs.
        case playlist(String?)
        case mix(MixSuggestionTarget)
        case artistTop(id: String, name: String)
    }

    let source: Source
    let session: MusicSession
    let playing: PlayerNowPlaying
    let door: MusicTVDoor
    @State private var model: TrackListModel?
    @State private var art = MusicTVCover()
    @State private var menu = false
    /// Play was pressed before the songs were there: it starts as soon as they are.
    @State private var playsWhenLoaded = false
    @FocusState private var focus: Place?
    @State private var last: Place?

    enum Place: Hashable {
        case play, shuffle, heart, more
        case song(String)
    }

    private var heart: Bool { source == .playlist(nil) }

    /// A list of the person's own, not one the core puts together.
    private var isList: Bool { if case .playlist = source { true } else { false } }

    /// Renaming, moving and downloading are for the devices in the hand; "…" only queues, and a mix needs none of it.
    private var hasMenu: Bool { if case .playlist(.some) = source { true } else { false } }

    var body: some View {
        let view = WorstCase.tracklist(model?.view)
        let head = Self.head(view?.screen)
        ZStack(alignment: .topLeading) {
            MusicTVPageGround(look: heart ? .heart : art.look)
            if case .error(let words, let retry) = view?.screen {
                MusicTVStatus(mode: .error, symbol: "wifi.exclamationmark", title: Self.failure(source), text: words, button: retry) { model?.retry() }
            } else {
                // One column for loading and loaded: the focus on Play stays on the same button.
                record(head, view)
                songs(view?.screen)
            }
            MusicTVCornerPill(playing: playing, door: door)
        }
        .musicTVPage()
        .animation(Theme.motion(SwiftlyMotion.standard), value: Self.waits(view?.screen))
        .defaultFocus($focus, last ?? .play, priority: .userInitiated)
        .onChange(of: focus) { _, now in if let now { last = now } }
        .tvFocusGuard("tracks", key: Self.waits(view?.screen))
        .musicTVRefocus(failed: Self.failed(view?.screen), free: { focus == nil }) { focus = .play }
        .musicTVNotice(view?.notice) { model?.dismissNotice() }
        .followsServerReturn(outage: view?.outage, loaded: head != nil, failed: Self.failed(view?.screen)) { model?.retry() }
        .musicTVMenu(opened: $menu) { more }
        #if DEBUG
        .task { if await MusicTVProof.opensMenu() { menu = true } }
        #endif
        .task {
            if model == nil {
                let made = make()
                model = made
                await made.start()
            }
            await model?.observe()
        }
        .task(id: CoverKey(known: head != nil, urls: head?.cover ?? head?.mosaic.first)) {
            guard let head, !heart else { return }
            await art.load(head.cover ?? head.mosaic.first)
        }
        // An empty list has a button of its own in the place of Play.
        .onChange(of: Self.isEmpty(view?.screen)) { _, _ in
            Task { @MainActor in await swiftlyTakeFocus(free: { focus == nil }) { focus = .play } }
        }
        .onChange(of: Self.waits(view?.screen)) { _, waits in
            guard !waits, playsWhenLoaded else { return }
            playsWhenLoaded = false
            if case .loaded = model?.view.screen { playAll() }
        }
    }

    private struct CoverKey: Equatable {
        let known: Bool
        let urls: ImageUrls?
    }

    private func make() -> TrackListModel {
        switch source {
        case .playlist(let id): session.playlistModel(playlistId: id)
        case .mix(let target): session.mixModel(target: target)
        case .artistTop(let id, let name): session.artistTopModel(artistId: id, name: name)
        }
    }

    private static func head(_ screen: TrackListScreen?) -> TrackListHead? {
        switch screen {
        case .loaded(let head, _), .empty(let head, _): head
        case .loading, .error, nil: nil
        }
    }

    private static func waits(_ screen: TrackListScreen?) -> Bool {
        switch screen {
        case .loading, nil: true
        case .loaded, .empty, .error: false
        }
    }

    private static func isEmpty(_ screen: TrackListScreen?) -> Bool { if case .empty = screen { true } else { false } }

    private static func failed(_ screen: TrackListScreen?) -> Bool { if case .error = screen { true } else { false } }

    private static func failure(_ source: Source) -> String {
        if case .playlist(.some) = source { String(localized: "Playlist nicht geladen") } else { String(localized: "Songs nicht geladen") }
    }

    @ViewBuilder private func songs(_ screen: TrackListScreen?) -> some View {
        switch screen {
        case .loaded(_, let rows):
            MusicTVSongList(songs: rows.map { MusicTVSong($0) }, top: MusicTVSpec.songTop, leading: MusicTVSpec.columnLeading,
                            width: MusicTVSpec.columnWidth, focus: $focus, mark: Place.song, play: play, actions: actions)
                .transition(.opacity)
        case .empty(_, let title):
            // The head stays, and "Abspielen" in it keeps the focus.
            MusicTVStatus(mode: .empty, symbol: heart ? "heart" : "music.note.list", title: isList ? String(localized: "Hier ist noch nichts") : title,
                          takesFocus: false)
                .frame(width: MusicTVSpec.columnWidth)
                .padding(.leading, MusicTVSpec.columnLeading)
        case .loading, .error, nil:
            MusicTVSongsPlaceholder(top: MusicTVSpec.songTop, leading: MusicTVSpec.columnLeading, width: MusicTVSpec.columnWidth).transition(.opacity)
        }
    }

    // MARK: Left column

    private func record(_ head: TrackListHead?, _ view: TrackListView?) -> some View {
        // Nothing to play in an empty list.
        let empty = Self.isEmpty(view?.screen)
        return MusicTVRecord(art: art, kind: kind(head), over: head?.caption, title: head?.title, facts: view?.outage ?? head?.facts) {
            if empty {
                // Quiet and without effect, yet it holds the focus: without any the remote would do nothing here.
                Button {} label: { Text(verbatim: view?.playLabel ?? String(localized: "Abspielen")) }
                    .buttonStyle(.musicTVPlay(loading: false))
                    .focused($focus, equals: .play)
                    .opacity(MusicTVSpec.idleButton)
            } else {
                Button(action: playAll) { Text(verbatim: view?.playLabel ?? String(localized: "Abspielen")) }
                    .buttonStyle(.musicTVPlay(loading: playsWhenLoaded))
                    .focused($focus, equals: .play)
            }
        } words: {
            if !empty {
                MusicTVWordButton(symbol: "shuffle", title: Text("Zufall")) { if head != nil { model?.shuffle(); session.recentChanged() } }
                    .focused($focus, equals: .shuffle)
                if let favourite = head?.favourite {
                    MusicTVWordButton(symbol: "plus", title: Text("Merken (Musik)"), onSymbol: "checkmark", on: favourite) { model?.togglePlaylistHeart() }
                        .focused($focus, equals: .heart)
                }
                if hasMenu {
                    MusicTVWordButton(symbol: "ellipsis", title: Text("Mehr")) { if head != nil { menu = true } }
                        .focused($focus, equals: .more)
                }
            }
        }
    }

    private func kind(_ head: TrackListHead?) -> MusicTVArtKind {
        if heart { return .heart }
        guard let head, head.cover == nil, head.mosaic.showsFour else { return .cover }
        return .four(head.mosaic, tintKey: head.tintKey)
    }

    private var more: [MusicTVMenuRow] {
        var rows = [
            MusicTVMenuRow(symbol: "forward.end", title: Text("Als Nächstes")) { model?.playAllNext() },
            MusicTVMenuRow(symbol: "music.note.list", title: Text("Ans Ende der Warteschlange")) { model?.addAllToQueue() },
        ]
        if case .playlist(.some(let id)) = source {
            rows.append(MusicTVMenuRow(symbol: "plus", title: Text("Zu Playlist hinzufügen")) { session.playlistEditModel().openAdd(.playlist(id: id)) })
        }
        return rows
    }

    private func actions(_ song: MusicTVSong) -> MusicTVSongActions? {
        guard let model, case .index(let at) = song.place else { return nil }
        return MusicTVSongActions(song: song, next: { model.playNext(at: at) }, queue: { model.addToQueue(at: at) },
                                  mix: { model.songMix(at: at) }, heart: { model.toggleSongHeart(at) })
    }

    // MARK: Playing

    private func playAll() {
        guard case .loaded(_, let rows) = model?.view.screen else { playsWhenLoaded = Self.waits(model?.view.screen); return }
        guard !rows.isEmpty else { return }
        model?.playAll()
        session.recentChanged()
    }

    private func play(_ song: MusicTVSong) {
        guard case .index(let at) = song.place else { return }
        model?.play(from: at)
        session.recentChanged()
    }
}
