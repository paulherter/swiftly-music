import SwiftUI
import SwiftlyDesign
import SwiftlyMusicCore

/// **An album on Apple TV: a record in the hand.** The sleeve large at the left with its name and buttons under it, all songs
/// beside it; only they scroll. "Mehr von" comes after the last song.
struct MusicTVAlbum: View {
    let albumId: String
    let session: MusicSession
    let playing: PlayerNowPlaying
    let door: MusicTVDoor
    @State private var model: AlbumModel?
    @State private var art = MusicTVCover()
    @State private var menu = false
    /// Play was pressed before the songs were there: it starts as soon as they are.
    @State private var playsWhenLoaded = false
    @FocusState private var focus: Place?
    @State private var last: Place?
    @Environment(\.musicPush) private var push

    enum Place: Hashable {
        case play, shuffle, heart, more
        case song(UInt32)
        case album(String)
    }

    private struct Loaded { let head: AlbumHead; let rows: [TrackRow] }
    private var loaded: Loaded? {
        switch model?.view.screen {
        case .loaded(let head, let rows): Loaded(head: head, rows: rows)
        case .empty(let head, _): Loaded(head: head, rows: [])
        default: nil
        }
    }

    private var failed: Bool { if case .error = model?.view.screen { true } else { false } }

    var body: some View {
        let loaded = loaded
        ZStack(alignment: .topLeading) {
            MusicTVPageGround(look: art.look)
            if case .error(let words, let retry) = model?.view.screen {
                MusicTVStatus(mode: .error, symbol: "wifi.exclamationmark", title: String(localized: "Album nicht geladen"), text: words, button: retry) { model?.retry() }
            } else {
                left(loaded?.head)
                if let loaded {
                    MusicTVSongs(head: loaded.head, rows: loaded.rows, focus: $focus, play: play(from:), actions: { actions($0, loaded.head) })
                        .transition(.opacity)
                } else {
                    MusicTVAlbumSongsPlaceholder().transition(.opacity)
                }
            }
            MusicTVCornerPill(playing: playing, door: door)
        }
        .musicTVPage()
        .animation(Theme.motion(SwiftlyMotion.standard), value: loaded == nil)
        // The buttons stand from the first frame, so the focus is on Play before the songs arrive; coming back it returns.
        .defaultFocus($focus, last ?? .play, priority: .userInitiated)
        .onChange(of: focus) { _, now in if let now { last = now } }
        .tvFocusGuard("album", key: loaded == nil)
        .musicTVRefocus(failed: failed, free: { focus == nil }) { focus = .play }
        .musicTVNotice(model?.view.notice) { model?.dismissNotice() }
        .followsServerReturn(outage: model?.view.outage, loaded: loaded != nil, failed: failed) { model?.retry() }
        .musicTVMenu(opened: $menu) { more }
        #if DEBUG
        .task { if await MusicTVProof.opensMenu() { menu = true } }
        #endif
        .task {
            if model == nil {
                let made = session.albumModel(albumId: albumId)
                model = made
                await made.start()
            }
            await model?.observe()
        }
        .task(id: CoverKey(known: loaded != nil, urls: loaded?.head.cover)) {
            guard let loaded else { return }
            await art.load(loaded.head.cover)
        }
        .onChange(of: loaded == nil) { _, waits in
            guard !waits, playsWhenLoaded else { return }
            playsWhenLoaded = false
            playAll()
        }
    }

    private struct CoverKey: Equatable {
        let known: Bool
        let urls: ImageUrls?
    }

    // MARK: Left column

    private func left(_ head: AlbumHead?) -> some View {
        MusicTVRecord(art: art, title: head?.title, line: head?.artistLine, facts: model?.view.outage ?? head?.facts) { playButton } words: { buttons(head) }
    }

    private var playButton: some View {
        Button(action: playAll) { Text(verbatim: model?.view.playLabel ?? String(localized: "Abspielen")) }
            .buttonStyle(.musicTVPlay(loading: playsWhenLoaded))
            .focused($focus, equals: .play)
    }

    @ViewBuilder private func buttons(_ head: AlbumHead?) -> some View {
        MusicTVWordButton(symbol: "shuffle", title: Text("Zufall")) { if loaded != nil { model?.shuffle(); session.recentChanged() } }
            .focused($focus, equals: .shuffle)
        // The core knows the heart only from the server.
        if let head, head.favouriteKnown {
            MusicTVWordButton(symbol: "plus", title: Text("Merken (Musik)"), onSymbol: "checkmark", on: head.favourite) { model?.toggleFavourite(.album) }
                .focused($focus, equals: .heart)
        }
        MusicTVWordButton(symbol: "ellipsis", title: Text("Mehr")) { if loaded != nil { menu = true } }
            .focused($focus, equals: .more)
    }

    private var more: [MusicTVMenuRow] {
        var rows = [
            MusicTVMenuRow(symbol: "forward.end", title: Text("Als Nächstes")) { model?.playNext() },
            MusicTVMenuRow(symbol: "music.note.list", title: Text("Ans Ende der Warteschlange")) { model?.addToQueue() },
            MusicTVMenuRow(symbol: "plus", title: Text("Zu Playlist hinzufügen")) { session.playlistEditModel().openAdd(.album(id: albumId)) },
        ]
        let artists = (loaded?.head.artists ?? []).compactMap { one in one.id.map { (id: $0, name: one.name) } }
        for artist in artists {
            rows.append(MusicTVMenuRow(symbol: "person", title: Text("Zu \(artist.name)")) { push(.artist(id: artist.id)) })
        }
        if artists.isEmpty, let artist = loaded?.head.artistId {
            rows.append(MusicTVMenuRow(symbol: "person", title: Text("Zum Künstler")) { push(.artist(id: artist)) })
        }
        return rows
    }

    private func actions(_ row: TrackRow, _ head: AlbumHead) -> MusicTVSongActions? {
        guard let model else { return nil }
        let at = Int(row.index)
        return MusicTVSongActions(song: MusicTVSong(row), next: { model.songPlayNext(at) }, queue: { model.songAddToQueue(at) }, mix: { model.songMix(at) },
                                  heart: head.favouriteKnown ? { model.toggleFavourite(.track(index: row.index)) } : nil, onAlbum: true)
    }

    // MARK: Playing

    private func playAll() {
        guard let loaded else { playsWhenLoaded = true; return }
        guard !loaded.rows.isEmpty else { return }
        model?.playAll()
        session.recentChanged()
    }

    private func play(from index: Int) {
        model?.play(from: index)
        session.recentChanged()
    }
}

// MARK: - The songs

/// The column beside the sleeve. More songs than the screen holds fade out at the bottom, because the list runs on there.
private struct MusicTVSongs: View {
    let head: AlbumHead
    let rows: [TrackRow]
    @FocusState.Binding var focus: MusicTVAlbum.Place?
    let play: (Int) -> Void
    let actions: (TrackRow) -> MusicTVSongActions?

    private var fade: MusicTVListFade {
        MusicTVListFade(top: MusicTVSpec.songTop, row: MusicTVSpec.songPitch, count: rows.count,
                        extra: MusicTVDiscHeading.room(rows.count { $0.discTitle != nil }))
    }

    var body: some View {
        ScrollView(.vertical) {
            LazyVStack(alignment: .leading, spacing: 0) {
                ForEach(rows, id: \.index) { row in
                    if let disc = row.discTitle { MusicTVDiscHeading(title: disc, first: row.index == rows.first?.index) }
                    Button { play(Int(row.index)) } label: { MusicTVSongRow(row: row) }
                        .buttonStyle(.tvRow(tall: true))
                        .focused($focus, equals: .song(row.index))
                        .musicTVSongMenu(actions(row))
                        .frame(height: MusicTVSpec.songPitch, alignment: .top)
                }
                if let moreBy = head.moreBy, !moreBy.albums.isEmpty { more(moreBy) }
            }
        }
        .scrollIndicators(.hidden)
        .contentMargins(.top, MusicTVSpec.listFadeTop, for: .scrollContent)
        // A focused row comes to rest above the fade, never in it.
        .contentMargins(.bottom, fade.runsOn ? fade.bottom : SwiftlyTokens.TV.Spacing.xl, for: .scrollContent)
        .mask { fade }
        .frame(width: MusicTVSpec.columnWidth)
        .padding(.top, MusicTVSpec.songTop - MusicTVSpec.listFadeTop)
        .focusSection()   // before the padding: a section reaching under the left column would take its presses
        .padding(.leading, MusicTVSpec.columnLeading)
    }

    /// The other albums, in the width of the column, so they never run over the sleeve.
    private func more(_ moreBy: MoreBy) -> some View {
        MusicTVRail(title: moreBy.title, entries: moreBy.albums.map { MusicTVEntry($0) }, focus: $focus, mark: MusicTVAlbum.Place.album,
                    growth: MusicTVSpec.columnInset)
            .padding(.top, Theme.railsSpacing)
    }
}

/// "CD 2" between the songs. The first one begins above the place of the first row, without the room a later one has over it.
struct MusicTVDiscHeading: View {
    let title: String
    let first: Bool

    private static var lift: CGFloat { MusicTVSpec.discGap + MusicTVSpec.songTop - MusicTVSpec.discTop }

    /// What so many headings add to the height of a list that begins with one.
    static func room(_ count: Int) -> CGFloat {
        count == 0 ? 0 : CGFloat(count) * (MusicTVSpec.discHeight + MusicTVSpec.discGap) - lift
    }

    var body: some View {
        Text(verbatim: title)
            .font(MusicTVType.disc)
            .foregroundStyle(SwiftlyTokens.Colors.textOnGlass.color)
            .opacity(MusicTVSpec.onGroundQuiet)
            .lineLimit(1)
            .padding(.leading, MusicTVSpec.columnInset)
            .frame(height: MusicTVSpec.discHeight)
            .padding(.top, MusicTVSpec.discGap - (first ? Self.lift : 0))
            .accessibilityAddTraits(.isHeader)
    }
}

/// The songs on their way, in the places they will have.
struct MusicTVAlbumSongsPlaceholder: View {
    var body: some View {
        MusicTVLate {
            VStack(spacing: MusicTVSpec.songPitch - MusicTVSpec.songRow) {
                ForEach(0 ..< MusicTVSpec.songBarCount, id: \.self) { at in
                    HStack(spacing: 0) {
                        MusicTVWaitBar(CGSize(width: MusicTVSpec.songBarNumber, height: MusicTVSpec.songBarNumber)).frame(width: MusicTVSpec.songNumber, alignment: .leading)
                        MusicTVWaitBar(CGSize(width: MusicTVSpec.songBars[at % MusicTVSpec.songBars.count], height: MusicTVSpec.songBarNumber))
                        Spacer(minLength: 0)
                        MusicTVWaitBar(MusicTVSpec.songBarTime)
                    }
                    .padding(.horizontal, MusicTVSpec.columnInset)
                    .frame(height: MusicTVSpec.songRow)
                }
            }
        }
        .frame(width: MusicTVSpec.columnWidth)
        .padding(.top, MusicTVSpec.songTop)
        .padding(.leading, MusicTVSpec.columnLeading)
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(Text("Lädt"))
    }
}

/// One song: number (the bars while it plays), title, guests in a second line, time. The white surface is the row style's.
struct MusicTVSongRow: View {
    let number: String
    let title: String
    var guests: String?
    let time: String?
    var playing = false
    @Environment(\.isFocused) private var focused

    init(row: TrackRow) {
        number = "\(row.number)"
        title = row.title
        guests = row.extraArtists
        time = row.duration
        playing = row.playing
    }

    /// A song the library lacks: nothing of it can play.
    init(outside track: OutsideTrack) {
        number = "\(track.index)"
        title = track.title
        time = track.duration
    }

    var body: some View {
        HStack(spacing: 0) {
            Group {
                if playing {
                    MusicPlayingBars(size: Theme.tabGlyph).foregroundStyle(accent)
                } else {
                    Text(verbatim: number).font(MusicTVType.rowNumber).monospacedDigit().opacity(MusicTVSpec.numberQuiet)
                }
            }
            .frame(width: MusicTVSpec.songNumber, alignment: .leading)
            VStack(alignment: .leading, spacing: 0) {
                Text(verbatim: title).font(MusicTVType.rowTitle).foregroundStyle(accent)
                if let guests, !guests.isEmpty {
                    Text(verbatim: guests).font(MusicTVType.rowSecond).opacity(MusicTVSpec.onGroundQuiet)
                }
            }
            .lineLimit(1)
            .frame(maxWidth: .infinity, alignment: .leading)
            if let time {
                Text(verbatim: time).font(MusicTVType.rowNumber).monospacedDigit().opacity(MusicTVSpec.numberQuiet)
                    .padding(.leading, SwiftlyTokens.TV.Spacing.md)
            }
        }
        .padding(.horizontal, MusicTVSpec.columnInset)
        .frame(height: MusicTVSpec.songRow)
        .contentShape(Rectangle())
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(Text(verbatim: [title, guests, time].compactMap { $0 }.joined(separator: ", ")))
        .accessibilityValue(playing ? Text("Läuft gerade") : Text(verbatim: ""))
    }

    /// The running song in the accent; on the white focus surface every row is dark.
    private var accent: Color {
        if focused { return Theme.reason }
        return playing ? Theme.accent : SwiftlyTokens.Colors.textOnGlass.color
    }
}
