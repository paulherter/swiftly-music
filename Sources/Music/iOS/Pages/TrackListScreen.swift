import SwiftUI
import SwiftlyDesign
import SwiftlyMusicCore

/// What a `TrackListScreen` shows: a playlist, Lieblingssongs (`nil`), or an instant mix.
enum TrackListSource: Hashable {
    case playlist(String?)
    case mix(MixSuggestionTarget)
    case artistTop(id: String, name: String)
}

extension TrackListSource {
    /// The page's route, under which `PageTintMemory` keeps its colour; none for an artist's Top-Songs.
    var route: MusicRoute? {
        switch self {
        case .playlist(let id?): .playlist(id: id)
        case .playlist(nil): .favourites
        case .mix(let target): .mix(target)
        case .artistTop: nil
        }
    }
}

/// **A playlist, Lieblingssongs, a mix or an artist's Top-Songs on `TrackListModel`**: the content page's frame
/// (`MusicContentPage`) with song rows. The core decides loading / loaded / empty / error and words every text. A playlist
/// the user may change also has the edit page: remove, drag, Fertig.
struct TrackListScreen: View {
    let source: TrackListSource
    let bottomClearance: CGFloat
    let back: () -> Void

    @State private var model: TrackListModel?
    @State private var builtFor: TrackListSource?
    /// The download field asked to stop or remove the list's download: the sheet asks first.
    @State private var removeDownloadAsked = false
    /// The edit page of a playlist stands.
    @State private var editing = false
    @Environment(\.musicPush) private var push
    @Environment(\.horizontalSizeClass) private var sizeClass
    private let edit = AppCore.shared.session.playlistEditModel()
    @State private var removals = SongRemovals()

    var body: some View {
        #if DEBUG
        let view = WorstCase.tracklist(model?.view)
        #else
        let view = model?.view
        #endif
        let head = view.flatMap(Self.head(of:))
        let edits = editing && Self.editable(view)
        page(view)
            .pageNotice(view?.notice) { model?.dismissNotice() }
            .followsServerReturn(outage: view?.outage, loaded: head != nil, failed: Self.stand(view) == .failed) { model?.retry() }
            .animation(Theme.reveal, value: editing)
            .animation(Theme.reveal, value: Self.stand(view))
            .onChange(of: head?.tintKey, initial: true) {
                if let head, !isMix { PageTintMemory.shared.remember(source.route, images: head.cover, tintKey: head.tintKey) }
            }
            .overlay {
                RemoveDownloadSheet(opened: $removeDownloadAsked, state: head.flatMap { Self.download(of: source, $0, topRows) } ?? .notLoaded,
                                    subject: isTop || head?.kind == .favourites || source == .playlist(RemoveDownloadSheet.Subject.singleSongsID)
                                        ? .songs : .playlist) {
                    if isTop { topRows.forEach { if $0.download != .notLoaded { model?.removeSongDownload(at: Int($0.index)) } } } else { model?.removeDownload() }
                }
            }
            #if DEBUG
            .onChange(of: ProofSteps.shared.step) { _, step in
                if step == "menu", let view, let head { openMenu(head, view) } else { ActionSheetState.shared.close() }
                editing = step == "edit"
            }
            .onChange(of: head != nil) { _, loaded in
                // Proof run: play once the list is there (`-MusicProofPlay all|shuffle`), like the album page.
                guard loaded, let model, let how = MusicProof.play else { return }
                if how == "shuffle" { model.shuffle() } else { model.playAll() }
                played()
            }
            #endif
            .onChange(of: view?.edit) { _, state in
                // The playlist is gone from the server: the page has nothing left to show.
                if state == .deleted { back() }
            }
            .onChange(of: view?.controls == nil) { _, readOnly in if readOnly { editing = false } }
            // The bar steps down for the edit page alone: with the last song gone the empty page stands, and it needs the bar.
            .onChange(of: edits) { _, on in MusicEditing.shared.active = on }
            // "Rückgängig" leads back into the editing; without the offer the empty page is no longer being edited.
            .task(id: Self.stand(view) != .songs && AppCore.shared.session.playlistEditModel().toast == nil) {
                guard editing, Self.stand(view) != .songs, AppCore.shared.session.playlistEditModel().toast == nil else { return }
                // A tap on it may just be bringing the songs back.
                guard (try? await Task.sleep(for: .milliseconds(600))) != nil else { return }
                editing = false
            }
            .onDisappear {
                if edits { MusicEditing.shared.active = false }
                if Self.stand(view) != .songs { editing = false }
            }
            .onAppear { if edits { MusicEditing.shared.active = true } }
            .task(id: source) {
                // Rebuild only for another source; on reappear the model keeps its page and only observing restarts.
                if model == nil || builtFor != source {
                    let session = AppCore.shared.session
                    let made: TrackListModel
                    switch source {
                    case .playlist(let id): made = session.playlistModel(playlistId: id)
                    case .mix(let target): made = session.mixModel(target: target)
                    case .artistTop(let id, let name): made = session.artistTopModel(artistId: id, name: name)
                    }
                    model = made
                    builtFor = source
                    await made.start()
                }
                await model?.observe()
            }
    }

    private static func head(of view: TrackListView) -> TrackListHead? {
        switch view.screen {
        case .loaded(let head, _), .empty(let head, _): head
        default: nil
        }
    }

    /// Which of the three pages stands. Loading and loaded are one page, so the rows arriving, sorted or removed never
    /// start its fade.
    private enum Stand { case songs, empty, failed }

    private static func stand(_ view: TrackListView?) -> Stand {
        switch view?.screen {
        case .empty: .empty
        case .error: .failed
        default: .songs
        }
    }

    /// Songs to remove or move: only then the edit page stands.
    static func editable(_ view: TrackListView?) -> Bool {
        if case .loaded = view?.screen { true } else { false }
    }

    private var failedTitle: String {
        switch source {
        case .playlist(_?): String(localized: "Playlist nicht geladen")
        default: String(localized: "Songs nicht geladen")
        }
    }

    @ViewBuilder
    private func page(_ view: TrackListView?) -> some View {
        switch view?.screen {
        case .error(let message, let retryLabel):
            PageFailed(title: failedTitle, message: message, retry: retryLabel, action: { model?.retry() }, back: back)
                .transition(.opacity)
        case .empty(let head, let title):
            PageEmpty(title: head.title, message: title, line: emptyLine(head, view), symbol: head.kind == .favourites ? "heart" : "music.note.list",
                      bottomClearance: bottomClearance, back: back) {
                // An own playlist without songs can still be renamed or deleted.
                if let view, view.controls != nil {
                    Button { openMenu(head, view) } label: {
                        Image(icon: "ellipsis", size: SwiftlyPartsTheme.iconGlyph).foregroundStyle(Theme.font).pageGlassDisc()
                    }
                    .buttonStyle(Theme.PressButton())
                    .accessibilityLabel(Text("Mehr"))
                }
            }
            .transition(.opacity)
        case .loaded(let head, let rows) where editing:
            editPage(head, rows).transition(.opacity)
        default:
            songPage(view).transition(.opacity)
        }
    }

    private func emptyLine(_ head: TrackListHead, _ view: TrackListView?) -> String? {
        switch head.kind {
        case .favourites: String(localized: "Tipp bei einem Song auf das Plus.")
        case .playlist where view?.controls != nil: String(localized: "Leg Songs über ihr Menü hinein.")
        default: nil
        }
    }

    // MARK: The page

    /// One view for loading and loaded, so the cover the tile brought along stays the same picture.
    private func songPage(_ view: TrackListView?) -> some View {
        let head = view.flatMap(Self.head(of:))
        return MusicContentPage(title: head?.title ?? "", hero: hero(head), bottomClearance: bottomClearance,
                                sleeve: SleeveText(title: head?.title, over: head?.caption, facts: head?.facts ?? "",
                                                   bars: playlistId != nil || source == .playlist(nil) ? .plain : .over),
                                back: back) {
            if let view, case .loaded(let head, let rows) = view.screen {
                PageActions(playLabel: view.playLabel, play: { model?.playAll(); played() },
                            shuffle: { model?.shuffle(); played() },
                            favourite: head.favourite.map { on in (on: on, toggle: { model?.togglePlaylistHeart() }) },
                            download: Self.download(of: source, head, rows).map { state in
                                PageActions.Download(state: state, loaded: rows.count(where: { $0.download == .loaded }), total: rows.count, tap: { downloadTapped(state) })
                            },
                            more: playlistId == nil ? nil : { openMenu(head, view) })
            } else { PageActionsPlaceholder(fields: placeholderFields) }
        } content: {
            Group {
                if let view, case .loaded(_, let rows) = view.screen { songs(rows, view) } else { RowsPlaceholder(song: true) }
            }
            .padding(.top, SwiftlyTokens.Spacing.xs)
        }
    }

    private var isTop: Bool { if case .artistTop = source { true } else { false } }

    private var topRows: [SongRow] {
        if case .loaded(_, let rows) = model?.view.screen { rows } else { [] }
    }

    /// Where the download of the whole list stands. An artist's Top-Songs are no list of the server: they load song by song,
    /// so their state is counted from the rows.
    private static func download(of source: TrackListSource, _ head: TrackListHead, _ rows: [SongRow]) -> DownloadState? {
        guard case .artistTop = source, !rows.isEmpty else { return head.download }
        let loaded = rows.count { $0.download == .loaded }
        if loaded == rows.count { return .loaded }
        if rows.contains(where: { $0.download.isUnderway }) { return .loading(done: UInt64(loaded), total: UInt64(rows.count)) }
        return rows.contains { $0.download == .failed } ? .failed : .notLoaded
    }

    private var isMix: Bool { if case .mix = source { true } else { false } }

    private var playlistId: String? {
        if case .playlist(let id) = source { id } else { nil }
    }

    /// As many actions as the loaded page has: shuffle, download (not for a mix), more (only a playlist), and a playlist's
    /// heart where the server keeps one (Navidrome does not).
    private var placeholderFields: Int {
        guard playlistId != nil else { return isMix ? 1 : 2 }
        return AppCore.shared.session.accounts.rows.first(where: \.active)?.service == .navidrome ? 3 : 4
    }

    private func hero(_ head: TrackListHead?) -> PageHero {
        if case .playlist(nil) = source { return PageHero(kind: .heart) }
        // Until the list has loaded, the tile that opened it knows the cover (`PageTintMemory`); a mix keeps its card's picture.
        let look = source.route.flatMap { PageTintMemory.shared.look(for: $0) }
        if let look, look.hasPicture, head == nil || isMix { return PageHero(images: look.cover, tintKey: look.tintKey, mosaic: look.mosaic) }
        return head.map { PageHero(images: $0.cover, tintKey: $0.tintKey, mosaic: $0.mosaic) } ?? PageHero(kind: .loading)
    }

    private func songs(_ rows: [SongRow], _ view: TrackListView) -> some View {
        #if DEBUG
        let _ = FirstFrame.mark()
        #endif
        let removable = view.controls != nil
        // Lazy: a playlist of 500 songs draws only the rows near the screen.
        return LazyVStack(spacing: 0) {
            ForEach(rows, id: \.rowKey) { row in
                StableRow(row: row, extra: AnyHashable(RowExtra(removable: removable, proof: proofOpen(row)))) { row in
                    SongRowView(row: row, play: { model?.play(from: Int(row.index)); played() },
                                actions: actions(row),
                                remove: removeAct(row, view),
                                proofOpen: proofOpen(row))
                }
                .equatable()
            }
        }
        // A removed song's gap closes in one move instead of a jump. Only the count: a new order or a changed row stays still.
        .animation(removable ? Motion.noticeMove : nil, value: rows.count)
        .modifier(RowCoversFirst(rows: rows))
        .contentListInset()
    }

    /// What a row shows besides its record: whether it swipes left to remove, and the DEBUG proof pull.
    private struct RowExtra: Hashable {
        let removable: Bool
        let proof: SwipeSide?
    }

    /// DEBUG proof only: the first row stands pulled open (`swipe-right` / `swipe-left`).
    private func proofOpen(_ row: SongRow) -> SwipeSide? {
        #if DEBUG
        guard row.index == 0 else { return nil }
        switch ProofSteps.shared.step {
        case "swipe-right": return .leading
        case "swipe-left": return .trailing
        default: return nil
        }
        #else
        return nil
        #endif
    }

    // MARK: Actions

    /// Empty or failed loads; underway or loaded asks (stop / remove) before the one remove intent runs.
    private func downloadTapped(_ state: DownloadState) {
        switch state {
        case .notLoaded, .failed:
            if isTop { topRows.forEach { if $0.download != .loaded { model?.downloadSong(at: Int($0.index)) } } } else { model?.download() }
        case .waiting, .loading, .loaded: removeDownloadAsked = true
        }
    }

    /// The playlist's menu: Zu Playlist hinzufügen for every one, the rest only where the core gives controls.
    private func openMenu(_ head: TrackListHead, _ view: TrackListView) {
        guard let playlistId else { return }
        var actions: [SwiftlySheetAction] = []
        var line: String?
        if case .loaded(_, let rows) = view.screen {
            line = String(localized: "\(rows.count) Songs")
            actions.append(SwiftlySheetAction(symbol: "plus", title: Text("Zu Playlist hinzufügen")) { edit.openAdd(.playlist(id: playlistId)) })
            actions.append(SwiftlySheetAction(symbol: "forward.end", title: Text("Als Nächstes")) { SwiftlyHaptics.tap(.light); model?.playAllNext() })
            actions.append(SwiftlySheetAction(symbol: "music.note.list", title: Text("Ans Ende der Warteschlange")) { SwiftlyHaptics.tap(.light); model?.addAllToQueue() })
            if view.controls != nil { actions.append(SwiftlySheetAction(symbol: "pencil", title: Text("Bearbeiten")) { editing = true }) }
        }
        if let controls = view.controls {
            actions.append(SwiftlySheetAction(symbol: "textformat", title: Text("Umbenennen")) {
                edit.ask(title: controls.renameTitle, button: controls.renameButton, initial: controls.name) { model?.renamePlaylist($0) }
            })
            actions.append(SwiftlySheetAction(symbol: "trash", title: Text(verbatim: controls.deleteLabel)) {
                edit.confirm(title: controls.deleteTitle, message: controls.deleteMessage, actionLabel: controls.deleteLabel) { model?.deletePlaylist() }
            })
        }
        guard !actions.isEmpty else { return }
        ActionSheetState.shared.open(ActionSheetRequest(
            header: .init(title: head.title, line: line, images: head.cover ?? head.mosaic.first, tintKey: head.tintKey), actions: actions))
    }

    /// The song's actions (menu and right swipe), the same shape every page builds.
    private func actions(_ row: SongRow) -> SongActions {
        let index = Int(row.index)
        return SongActions(
            next: { model?.playNext(at: index) },
            queue: { model?.addToQueue(at: index) },
            mix: { model?.songMix(at: index) },
            playlist: { edit.openAdd(.songs(ids: [row.id])) },
            heart: (on: row.favourite, toggle: { model?.toggleSongHeart(index) }),
            album: row.albumId.map { id in { musicPush(push, album: id, images: row.images, tintKey: row.tintKey) } },
            download: DownloadAction(state: row.download,
                                     loadLabel: model?.view.downloadLabel ?? String(localized: "Laden"),
                                     removeLabel: model?.view.removeDownloadLabel ?? String(localized: "Download entfernen"),
                                     load: { model?.downloadSong(at: index) }, remove: { model?.removeSongDownload(at: index) }),
            artists: row.artists,
            openArtist: { push(.artist(id: $0)) },
            song: .init(title: row.title, line: row.line, images: row.images, tintKey: row.tintKey))
    }

    /// Swipe left on a row of an editable playlist: the song leaves it with the finger, a note offers the way back.
    private func removeAct(_ row: SongRow, _ view: TrackListView) -> SwipeAct? {
        guard let controls = view.controls, case .playlist = source else { return nil }
        return SwipeAct(symbol: "minus.circle", label: LocalizedStringKey(controls.removeLabel), color: Theme.error, destructive: true, leaves: true) {
            remove(row)
        }
    }

    /// The swiped row leaves the screen first: by then the list may have moved, or lost the song.
    private func remove(_ swiped: SongRow) {
        guard let row = Self.standing(swiped, in: topRows) else { return }
        model?.removeSong(at: Int(row.index))
        removals.removed(.init(index: Int(row.index), id: row.id, title: row.title), tell: edit) {
            // The core puts the song to the place it was removed from, after the edits still being saved.
            model?.restoreSong(at: $0.index, trackId: $0.id)
        }
    }

    /// The same row where it stands now; `nil` once it is gone.
    static func standing(_ row: SongRow, in rows: [SongRow]) -> SongRow? { rows.first { $0.rowKey == row.rowKey } }

    // MARK: Edit page

    /// The playlist's songs with a minus in front and the system's drag handle at the end (it scrolls the list along while
    /// dragging); the core keeps the order optimistic.
    private func editPage(_ head: TrackListHead, _ rows: [SongRow]) -> some View {
        List {
            ForEach(rows, id: \.rowKey) { row in
                HStack(spacing: 0) {
                    Button { remove(row) } label: {
                        Image(icon: "minus.circle", size: 20)   // token-lint: allow template Playlist bearbeiten
                            .font(.app(size: 20))   // token-lint: allow template Playlist bearbeiten
                            .foregroundStyle(Theme.fontQuiet)
                            .frame(width: SwiftlyTokens.Size.controlHeight, height: SwiftlyTokens.Size.controlHeight)
                            .contentShape(Rectangle())
                    }
                    .buttonStyle(Theme.PressButton())
                    .accessibilityLabel(Text(verbatim: row.title + ", " + String(localized: "Aus Playlist entfernen")))
                    SongRowContent(row: row, leading: 0) { EmptyView() }
                        // One stop, read first: the system names its drag handle after the row's first words.
                        .accessibilityElement(children: .combine)
                        .accessibilitySortPriority(1)
                }
                .padding(.leading, SwiftlyTokens.Spacing.sm)
                .listRowInsets(EdgeInsets())
                .listRowBackground(Color.clear)
                .listRowSeparator(.hidden)
            }
            .onMove { from, before in
                guard let start = from.first else { return }
                model?.moveSong(from: start, to: before > start ? before - 1 : before)
            }
        }
        .animation(Motion.noticeMove, value: rows.count)   // the gap of a removed song closes; the drag itself is the system's
        .listStyle(.plain)
        .scrollContentBackground(.hidden)
        .environment(\.editMode, .constant(.active))
        .contentMargins(.top, SwiftlyTokens.Spacing.xs, for: .scrollContent)
        .contentMargins(.bottom, bottomClearance, for: .scrollContent)
        .musicReadColumn(wide: Theme.isWide(sizeClass))
        .fadingUnderSubpageHeader(title: head.title, back: { editing = false }) {
            Button { editing = false } label: {
                Text("Fertig")
                    .growing(Theme.bodyLargeStep).fontWeight(.semibold)
                    .foregroundStyle(Theme.accent)
                    .frame(minHeight: SwiftlyTokens.Size.controlHeight)
                    .contentShape(Rectangle())
            }
            .buttonStyle(SwiftlyWashPressStyle(.dim))
        }
        .background { Theme.reason.ignoresSafeArea() }
        .background(EditSwipeEnd { editing = false })
        .toolbar(.hidden, for: .navigationBar)
    }

    /// A playlist was played: the recently-heard rail on Start changes (the core puts playlists, not mixes, into it).
    private func played() { AppCore.shared.session.recentChanged() }
}

#if DEBUG
/// DEBUG: time from building the song list to the next screen refresh, printed once (`-MusicFake500` makes the list long).
@MainActor
enum FirstFrame {
    private static var done = false
    private static var start = 0.0
    private static var link: CADisplayLink?
    private static let target = Tick()

    static func mark() {
        guard !done else { return }
        done = true
        start = CACurrentMediaTime()
        let link = CADisplayLink(target: target, selector: #selector(Tick.fire))
        link.add(to: .main, forMode: .common)
        Self.link = link
    }

    @MainActor
    final class Tick: NSObject {
        @objc func fire() {
            let ms = (CACurrentMediaTime() - FirstFrame.start) * 1000
            FirstFrame.link?.invalidate()
            print("[music-ui] firstframe tracklist ms=\(Int(ms))"); fflush(stdout)
            SwipeLog.add("firstframe tracklist ms=\(Int(ms))")
        }
    }
}
#endif

/// **A playlist's rows come with their covers** (Hauptchat 07.12.: the song covers stood grey for two or three frames
/// after the list arrived). Every song of a playlist has its own cover, and none of them is known before the list is.
/// The first screen of covers is loaded into the picture memory before the rows show, so `Picture` finds each one in
/// its first frame; after `wait` the rows show anyway and a slow cover fades in as before. Once shown, rows stay shown.
private struct RowCoversFirst: ViewModifier {
    let rows: [SongRow]
    @Environment(\.displayScale) private var displayScale
    @State private var shown = false

    /// About one screen of rows.
    private static let ahead = 10
    private static let wait: Duration = .milliseconds(350)

    private var addresses: [URL] {
        rows.prefix(Self.ahead).compactMap { $0.images?.tier(pixels: LibraryMetric.songCover * displayScale) }
    }

    func body(content: Content) -> some View {
        // Only asked until the rows show: covers already in memory show the rows in the very first frame.
        let ready = shown || addresses.allSatisfy { ImageCache.shared.image($0) != nil }
        // Two separate tasks race, whichever ends first shows the rows. One task group did not work: a group only
        // returns once every child is done, and the loads child cannot be cancelled (`ImageCache.load` waits on the
        // cache's own, unstructured load), so the rows waited for the slowest cover, not 350 ms.
        content
            .opacity(ready ? 1 : 0)
            // The placeholder stays until the rows show: no empty gap in between.
            .overlay(alignment: .top) { if !ready { RowsPlaceholder(song: true).transition(.opacity) } }
            .animation(Theme.reveal, value: ready)
            .task(id: ready) {
                guard !ready else { shown = true; return }
                // The size `Picture` decodes a row cover at, so the row finds this very image in memory.
                let border = Int(LibraryMetric.songCover * 3.2)
                let missing = addresses.filter { ImageCache.shared.image($0) == nil }
                await withTaskGroup(of: Void.self) { loads in
                    for url in missing { loads.addTask { _ = await ImageCache.shared.load(url, border: border) } }
                }
                shown = true
            }
            .task(id: ready) {
                guard !ready else { return }
                // The wait is over: the rows show, the loads go on in the cache and a slow cover fades in.
                guard (try? await Task.sleep(for: Self.wait)) != nil else { return }
                shown = true
            }
    }
}
