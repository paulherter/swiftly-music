import SwiftUI
import SwiftlyDesign
import SwiftlyMusicCore

/// **An artist on Apple TV**: the photo, in the form of a cover, with name and buttons stands at the left, beside it the Top-Songs and then one row
/// of tiles after the other. Only that column scrolls, and it rests with a heading at its top.
struct MusicTVArtist: View {
    let artistId: String
    let session: MusicSession
    let playing: PlayerNowPlaying
    let door: MusicTVDoor
    @State private var model: ArtistModel?
    @State private var art = MusicTVCover()
    /// The rows have left their beginning: they stand where the pill is.
    @State private var scrolled = false
    /// Play was pressed before the page was there: it starts as soon as it is.
    @State private var playsWhenLoaded = false
    @FocusState private var focus: Place?
    @State private var last: Place?

    enum Place: Hashable {
        case play, shuffle, heart
        case song(String)
        /// Row and tile: one album may stand in two rows.
        case tile(row: String, id: String)
    }

    private struct Loaded {
        let head: ArtistHead
        let songs: [MusicTVSong]
        let rails: [Rail]
        /// Albums, singles or songs of their own.
        let own: Bool
    }

    private struct Rail: Identifiable {
        let id: String
        let title: String
        let entries: [MusicTVEntry]
    }

    var body: some View {
        let view = WorstCase.artist(model?.view)
        let loaded = Self.loaded(view)
        ZStack(alignment: .topLeading) {
            MusicTVPageGround(look: art.look)
            if case .error(let words, let retry) = view?.screen {
                MusicTVStatus(mode: .error, symbol: "wifi.exclamationmark", title: String(localized: "Künstler nicht geladen"), text: words, button: retry) { model?.retry() }
            } else {
                // One column for loading and loaded: the focus on Play stays on the same button.
                MusicTVRecord(art: art, kind: .person, title: loaded?.head.name, facts: view?.outage ?? loaded?.head.facts) { playButton(view, loaded) } words: { buttons(view, loaded) }
                column(view, loaded)
            }
            MusicTVCornerPill(playing: playing, door: door)
                .opacity(scrolled ? 0 : 1)
                .disabled(scrolled)
                .accessibilityHidden(scrolled)
                .animation(Theme.motion(SwiftlyMotion.standard), value: scrolled)
        }
        .musicTVPage()
        .animation(Theme.motion(SwiftlyMotion.standard), value: loaded == nil)
        .defaultFocus($focus, last ?? .play, priority: .userInitiated)
        .onChange(of: focus) { _, now in if let now { last = now } }
        .tvFocusGuard("artist", key: loaded == nil)
        .musicTVRefocus(failed: Self.failed(view), free: { focus == nil }) { focus = .play }
        .musicTVNotice(view?.notice) { model?.dismissNotice() }
        .followsServerReturn(outage: view?.outage, loaded: loaded != nil, failed: Self.failed(view)) { model?.retry() }
        .followsRequests(loaded?.rails.contains { $0.id == Self.missing } == true)
        .task {
            if model == nil {
                let made = session.artistModel(artistId: artistId)
                model = made
                await made.start()
            }
            await model?.observe()
        }
        .task(id: CoverKey(known: loaded != nil, urls: loaded.flatMap { $0.head.photo ?? $0.head.hero ?? $0.head.standIn })) {
            guard let head = loaded?.head else { return }
            let photo = head.photo ?? head.hero ?? head.standIn   // without a photo a cover of theirs
            photo?.lend(head.imageAuth)
            await art.load(photo)
        }
        .onChange(of: loaded == nil) { _, waits in
            guard !waits, playsWhenLoaded else { return }
            playsWhenLoaded = false
            play()
        }
    }

    private struct CoverKey: Equatable {
        let known: Bool
        let urls: ImageUrls?
    }

    private static let missing = "missing"

    private static func failed(_ view: ArtistView?) -> Bool { if case .error = view?.screen { true } else { false } }

    private static func loaded(_ view: ArtistView?) -> Loaded? {
        guard let view, case .loaded(let head, let top, let albums, let singles, let lacking, let similar, let appearsOn) = view.screen else { return nil }
        (albums + singles + appearsOn).forEach { $0.lendImageAuth() }
        var lacks: [MusicTVEntry] = []
        #if DEBUG
        let absent = HolenProof.patched(lacking)
        #else
        let absent = lacking
        #endif
        for release in AppCore.shared.session.requests.isOn ? absent : [] {
            let entry = MusicTVEntry(release)
            entry.images?.lend(release.imageAuth)
            lacks.append(entry)
        }
        // In the order of the drawing: what is missing stands beside the albums, before the singles.
        let rails: [Rail] = [
            Rail(id: "albums", title: view.albumsTitle, entries: albums.map { MusicTVEntry($0) }),
            Rail(id: missing, title: view.missingTitle, entries: lacks),
            Rail(id: "singles", title: view.singlesTitle, entries: singles.map { MusicTVEntry($0) }),
            Rail(id: "similar", title: view.similarTitle, entries: similar.compactMap { MusicTVEntry($0) }),
            Rail(id: "appears", title: view.appearsTitle, entries: appearsOn.map { MusicTVEntry($0) }),
        ].filter { !$0.entries.isEmpty }
        return Loaded(head: head, songs: top.prefix(MusicTVSpec.topSongs).map { MusicTVSong($0) }, rails: rails,
                      own: !(top.isEmpty && albums.isEmpty && singles.isEmpty))
    }

    // MARK: Left column

    @ViewBuilder private func playButton(_ view: ArtistView?, _ loaded: Loaded?) -> some View {
        if loaded?.own != false {
            Button(action: play) { Text(verbatim: view?.playLabel ?? String(localized: "Abspielen")) }
                .buttonStyle(.musicTVPlay(loading: playsWhenLoaded))
                .focused($focus, equals: .play)
        }
    }

    @ViewBuilder private func buttons(_ view: ArtistView?, _ loaded: Loaded?) -> some View {
        if loaded?.own != false {
            MusicTVWordButton(symbol: "shuffle", title: Text("Zufall")) { if loaded != nil { model?.shuffle(); session.recentChanged() } }
                .focused($focus, equals: .shuffle)
        }
        if let favourite = loaded?.head.favourite {
            MusicTVWordButton(symbol: "plus", title: Text("Merken (Musik)"), onSymbol: "checkmark", on: favourite) { model?.toggleArtistHeart() }
                .focused($focus, equals: .heart)
        }
    }

    // MARK: Songs and rows

    @ViewBuilder private func column(_ view: ArtistView?, _ loaded: Loaded?) -> some View {
        if let view, let loaded {
            if loaded.songs.isEmpty, loaded.rails.isEmpty {
                MusicTVStatus(mode: .empty, symbol: NoCover.person, title: String(localized: "Noch keine Musik von diesem Künstler"),
                              button: String(localized: "Neu laden")) { model?.load() }
                    .frame(width: MusicTVSpec.columnWidth)
                    .padding(.leading, MusicTVSpec.columnLeading)
            } else {
                MusicTVShelf(heights: heights(loaded), top: MusicTVSpec.artistShelfTop, at: block(loaded), scrolled: { scrolled = $0 }) {
                    if !loaded.songs.isEmpty { songs(view.topSongsTitle, loaded.songs) }
                    ForEach(loaded.rails) { rail in
                        MusicTVRail(title: rail.title, entries: rail.entries, focus: $focus, mark: { Place.tile(row: rail.id, id: $0) },
                                    growth: MusicTVSpec.railGrowth + MusicTVSpec.columnHead)
                    }
                }
                .frame(width: Theme.screenWidth - MusicTVSpec.columnLeading + MusicTVSpec.railGrowth)
                .focusSection()
                .padding(.leading, MusicTVSpec.columnLeading - MusicTVSpec.railGrowth)
                .transition(.opacity)
            }
        } else {
            MusicTVSongsPlaceholder(top: MusicTVSpec.artistShelfTop + MusicTVSpec.topSongsTitle, leading: MusicTVSpec.columnLeading, width: MusicTVSpec.columnWidth)
                .transition(.opacity)
        }
    }

    private func songsHeight(_ count: Int) -> CGFloat {
        MusicTVSpec.topSongsTitle + CGFloat(count) * MusicTVSpec.artistSongPitch + MusicTVSpec.topSongsAfter
    }

    private func heights(_ loaded: Loaded) -> [CGFloat] {
        (loaded.songs.isEmpty ? [] : [songsHeight(loaded.songs.count)]) + loaded.rails.map { _ in MusicTVSpec.railBlock }
    }

    /// The block that holds the focus.
    private func block(_ loaded: Loaded) -> Int? {
        switch focus {
        case .song: 0
        case .tile(let row, _): loaded.rails.firstIndex { $0.id == row }.map { $0 + (loaded.songs.isEmpty ? 0 : 1) }
        default: nil
        }
    }

    private func songs(_ title: String, _ songs: [MusicTVSong]) -> some View {
        VStack(alignment: .leading, spacing: 0) {
            MusicTVBlockTitle(title: title)
                .padding(.leading, MusicTVSpec.columnHead)
                .frame(height: MusicTVSpec.topSongsTitle, alignment: .top)
            ForEach(Array(songs.enumerated()), id: \.element.rowKey) { at, song in
                Button { play(song) } label: { MusicTVSongLine(song: song, number: at + 1) }
                    .buttonStyle(.tvRow(tall: true))
                    .focused($focus, equals: .song(song.id))
                    .musicTVSongMenu(actions(song))
                    .frame(height: MusicTVSpec.artistSongPitch, alignment: .top)
            }
        }
        .frame(width: MusicTVSpec.columnWidth, height: songsHeight(songs.count), alignment: .topLeading)
        .padding(.leading, MusicTVSpec.railGrowth)
    }

    // MARK: Playing

    private func play() {
        guard let view = model?.view, case .loaded(_, let top, _, _, _, _, _) = view.screen else { playsWhenLoaded = true; return }
        // Without top songs "play top" has nothing to start; the shuffle takes everything there is.
        if top.isEmpty { model?.shuffle() } else { model?.playTop() }
        session.recentChanged()
    }

    private func play(_ song: MusicTVSong) {
        guard case .index(let at) = song.place else { return }
        model?.play(from: at)
        session.recentChanged()
    }

    private func actions(_ song: MusicTVSong) -> MusicTVSongActions? {
        guard let model, case .index(let at) = song.place else { return nil }
        return MusicTVSongActions(song: song, next: { model.songPlayNext(at) }, queue: { model.songAddToQueue(at) },
                                  mix: { model.songMix(at) }, heart: { model.toggleSongHeart(at) })
    }
}
