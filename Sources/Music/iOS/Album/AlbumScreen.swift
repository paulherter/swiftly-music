import SwiftUI
import SwiftlyDesign
import SwiftlyMusicCore

/// **One album on `AlbumModel`**: the Player's series page with a square cover (`MusicContentPage`), songs where the
/// episodes stand. `AlbumView.screen` decides loading / loaded / empty / error, the core words the facts and the errors.
/// The model comes from the session once the page appears; its `observe()` runs as long as the page stands and follows the
/// player's song, so the row of the song that plays carries the marker.
struct AlbumScreen: View {
    let albumId: String
    let bottomClearance: CGFloat
    let back: () -> Void

    @State private var model: AlbumModel?
    @State private var builtFor: String?
    /// The download field asked to stop or remove the album's download: the sheet asks first.
    @State private var removeDownloadAsked = false
    @Environment(\.musicPush) private var push

    private var route: MusicRoute { .album(id: albumId) }

    var body: some View {
        #if DEBUG
        let view = WorstCase.album(model?.view)
        #else
        let view = model?.view
        #endif
        let head = view.flatMap(Self.head(of:))
        page(view)
            // Only failed or not: loading to loaded fades inside the page, its rows stay still.
            .animation(Theme.reveal, value: Self.failed(view))
            .pageNotice(view?.notice) { model?.dismissNotice() }
            .onChange(of: head?.tintKey, initial: true) {
                if let head { PageTintMemory.shared.remember(route, images: head.cover, tintKey: head.tintKey) }
            }
            .overlay {
                RemoveDownloadSheet(opened: $removeDownloadAsked, state: head?.download ?? .notLoaded,
                                    subject: .album) { model?.removeDownload() }
            }
            .followsServerReturn(outage: view?.outage, loaded: view.flatMap(Self.head(of:)) != nil, failed: Self.failed(view)) { model?.retry() }
            #if DEBUG
            .onChange(of: Self.isLoaded(view)) { _, loaded in
                // Proof run: play once the tracks are there (`-MusicProofPlay all|shuffle`).
                guard loaded, let model, let how = MusicProof.play else { return }
                if how == "shuffle" { model.shuffle() } else { model.playAll() }
                played()
            }
            #endif
            .task(id: albumId) {
                // Rebuild only for another album; on reappear the model keeps its page and only observing restarts.
                if model == nil || builtFor != albumId {
                    let made = AppCore.shared.session.albumModel(albumId: albumId)
                    model = made
                    builtFor = albumId
                    await made.start()
                }
                await model?.observe()
            }
    }

    private static func head(of view: AlbumView) -> AlbumHead? {
        switch view.screen {
        case .loaded(let head, _), .empty(let head, _): head
        default: nil
        }
    }

    #if DEBUG
    private static func isLoaded(_ view: AlbumView?) -> Bool {
        if case .loaded = view?.screen { return true }
        return false
    }
    #endif

    private static func failed(_ view: AlbumView?) -> Bool {
        if case .error = view?.screen { true } else { false }
    }

    @ViewBuilder
    private func page(_ view: AlbumView?) -> some View {
        if case .error(let message, let retryLabel) = view?.screen {
            PageFailed(title: String(localized: "Album nicht geladen"), message: message, retry: retryLabel,
                       action: { model?.retry() }, back: back)
                .transition(.opacity)
        } else {
            content(view).transition(.opacity)
        }
    }

    // MARK: The page

    /// One view for loading and loaded, so the cover the tile brought along stays the same picture.
    private func content(_ view: AlbumView?) -> some View {
        let head = view.flatMap(Self.head(of:))
        return MusicContentPage(title: head?.title ?? "", hero: hero(head), bottomClearance: bottomClearance, sleeve: sleeve(head), back: back) {
            if let view, case .loaded(let head, let rows) = view.screen {
                buttons(view.playLabel, head, rows)
            } else if head == nil { PageActionsPlaceholder() }
        } content: {
            // One over the other, so the placeholder fades out under the songs.
            ZStack(alignment: .top) {
                switch view?.screen {
                case .loaded(let head, let rows): songs(head, rows).transition(.opacity)
                case .empty(_, let title): PageMessage(title: title).transition(.opacity)
                default: TrackRowsPlaceholder().transition(.opacity)
                }
            }
            .animation(Theme.reveal, value: head == nil)
        }
    }

    /// A function of its own with typed parts: in one expression the compiler (6.4) gave up on it.
    private func buttons(_ playLabel: String, _ head: AlbumHead, _ rows: [TrackRow]) -> PageActions {
        var heart: (on: Bool, toggle: () -> Void)?
        // The core knows the heart only from the server: a page read from the device has none.
        if head.favouriteKnown { heart = (on: head.favourite, toggle: { model?.toggleFavourite(.album) }) }
        let loaded = rows.filter { $0.download == .loaded }.count
        let download = PageActions.Download(state: head.download, loaded: loaded, total: rows.count, tap: { downloadTapped(head.download) })
        return PageActions(playLabel: playLabel, play: { model?.playAll(); played() }, shuffle: { model?.shuffle(); played() },
                           favourite: heart, download: download, more: { openMenu(head) })
    }

    private func sleeve(_ head: AlbumHead?) -> SleeveText {
        guard let head else { return SleeveText() }
        let names = ArtistPick.reachable(head.artists).map { artist in
            SleeveText.Name(name: artist.name) { if let id = artist.id { openArtist(id) } }
        }
        return SleeveText(title: head.title, line: head.artistLine, names: names, openLine: openArtists(head), facts: head.facts)
    }

    private func hero(_ head: AlbumHead?) -> PageHero {
        if let head { return PageHero(images: head.cover, tintKey: head.tintKey) }
        // Until the album has loaded, the tile that opened it knows the cover (`PageTintMemory`).
        guard let look = PageTintMemory.shared.look(for: route), let cover = look.cover else { return PageHero(kind: .loading) }
        return PageHero(images: cover, tintKey: look.tintKey)
    }

    private func songs(_ head: AlbumHead, _ rows: [TrackRow]) -> some View {
        VStack(alignment: .leading, spacing: 0) {
            AlbumTrackList(rows: rows, play: { model?.play(from: $0); played() }, actions: { actions($0, head: head) })
                .contentListInset()
            AlbumFooter(date: head.releaseDate, summary: head.summary, label: head.label)
                .contentListInset()
            if let moreBy = head.moreBy { MoreByArtistRail(moreBy: moreBy) }
        }
    }

    // MARK: Actions

    private func openArtist(_ id: String) {
        push(.artist(id: id))
    }

    private func openArtists(_ head: AlbumHead) -> (() -> Void)? {
        if !ArtistPick.reachable(head.artists).isEmpty { return { ArtistPick.open(head.artists) { openArtist($0) } } }
        return head.artistId.map { id in { openArtist(id) } }
    }

    /// Empty or failed loads; underway or loaded asks (stop / remove) before the one remove intent runs.
    private func downloadTapped(_ state: DownloadState) {
        switch state {
        case .notLoaded, .failed: model?.download()
        case .waiting, .loading, .loaded: removeDownloadAsked = true
        }
    }

    private func openMenu(_ head: AlbumHead) {
        var actions = [
            SwiftlySheetAction(symbol: "plus", title: Text("Zu Playlist hinzufügen")) { AppCore.shared.session.playlistEditModel().openAdd(.album(id: albumId)) },
            SwiftlySheetAction(symbol: "forward.end", title: Text("Als Nächstes")) { SwiftlyHaptics.tap(.light); model?.playNext() },
            SwiftlySheetAction(symbol: "music.note.list", title: Text("Ans Ende der Warteschlange")) { SwiftlyHaptics.tap(.light); model?.addToQueue() },
        ]
        for artist in ArtistPick.reachable(head.artists) {
            actions.append(SwiftlySheetAction(symbol: "person", title: Text("Zu \(artist.name)")) { if let id = artist.id { openArtist(id) } })
        }
        ActionSheetState.shared.open(ActionSheetRequest(
            header: .init(title: head.title, line: head.artistLine, images: head.cover, tintKey: head.tintKey), actions: actions))
    }

    private func actions(_ row: TrackRow, head: AlbumHead) -> SongActions {
        let index = Int(row.index)
        let names = row.artists.map(\.name).joined(separator: ", ")
        var heart: (on: Bool, toggle: () -> Void)?
        if head.favouriteKnown { heart = (on: row.favourite, toggle: { model?.toggleFavourite(.track(index: row.index)) }) }
        return SongActions(
            next: { model?.songPlayNext(index) },
            queue: { model?.songAddToQueue(index) },
            mix: { model?.songMix(index) },
            playlist: { AppCore.shared.session.playlistEditModel().openAdd(.songs(ids: [row.id])) },
            heart: heart,
            download: DownloadAction(state: row.download, load: { model?.downloadSong(index) }, remove: { model?.removeSongDownload(index) }),
            artists: row.artists, openArtist: { openArtist($0) },   // no "Zum Album": this is the album
            song: .init(title: row.title, line: names.isEmpty ? head.artistLine : names, images: head.cover, tintKey: head.tintKey))
    }

    /// An album started: the recently-heard rail on Start changes.
    private func played() { AppCore.shared.session.recentChanged() }
}
