import SwiftlyDesign
import SwiftlyMusicCore
import SwiftUI

/// **A playlist, Lieblingssongs, a mix or an artist's Top-Songs on iPad and Mac**: the shared frame with the numbered songs, on
/// the same `TrackListModel` as the phone's page. A playlist that belongs to the listener can be renamed, deleted and put in
/// another order: on the Mac the rows are dragged as they stand, on the iPad "Bearbeiten" brings grips.
struct WideTrackListPage: View {
    let source: TrackListSource
    let bottomClearance: CGFloat
    /// The playlist is gone: the page has nothing left to show.
    let back: () -> Void

    @State private var model: TrackListModel?
    @State private var builtFor: TrackListSource?
    @State private var editing = false
    /// A row is held.
    @State private var holds = false
    @State private var removals = SongRemovals()
    @Environment(\.musicPush) private var push
    private let edit = AppCore.shared.session.playlistEditModel()

    init(source: TrackListSource, bottomClearance: CGFloat, back: @escaping () -> Void) {
        self.source = source
        self.bottomClearance = bottomClearance
        self.back = back
        let route: MusicRoute = if case .artistTop(let id, let name) = source { .artistTop(id: id, name: name) } else { source.route ?? .favourites }
        let ready = WideAhead.shared.model(route, as: TrackListModel.self)
        _model = State(initialValue: ready)
        _builtFor = State(initialValue: ready == nil ? nil : source)
    }

    var body: some View {
        #if DEBUG
        let view = WorstCase.tracklist(model?.view)
        #else
        let view = model?.view
        #endif
        let head = view.flatMap(Self.head(of:))
        WideHold(waits: Self.waits(view)) { loads in page(loads ? nil : view) }
            .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .top)
            .wideGround(nil)
            .animation(Theme.reveal, value: Self.failed(view))
            .pageNotice(view?.notice) { model?.dismissNotice() }
            .followsServerReturn(outage: view?.outage, loaded: head != nil, failed: Self.failed(view)) { model?.retry() }
            .onChange(of: head?.tintKey, initial: true) {
                if let head { PageTintMemory.shared.remember(source.route, images: head.cover, tintKey: head.tintKey) }
            }
            .onChange(of: view?.edit) { _, state in if state == .deleted { back() } }
            .onChange(of: view?.controls == nil) { _, readOnly in if readOnly { editing = false } }
            // "Rückgängig" leads back into the editing; without the offer the empty page is no longer being edited.
            .task(id: Self.emptied(view) && edit.toast == nil) {
                guard editing, Self.emptied(view), edit.toast == nil else { return }
                // A tap on it may just be bringing the songs back.
                guard (try? await Task.sleep(for: .milliseconds(600))) != nil else { return }
                editing = false
            }
            .background { if editing, !Self.emptied(view) { Color.clear.swiftlyEscapeLayer { editing = false } } }
            .task(id: source) {
                // Rebuild only for another source; on reappear the model keeps its page and only observing restarts.
                if model == nil || builtFor != source {
                    let session = AppCore.shared.session
                    let made = switch source {
                    case .playlist(let id): session.playlistModel(playlistId: id)
                    case .mix(let target): session.mixModel(target: target)
                    case .artistTop(let id, let name): session.artistTopModel(artistId: id, name: name)
                    }
                    model = made
                    builtFor = source
                    editing = false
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

    private static func rows(_ view: TrackListView?) -> [SongRow] {
        if case .loaded(_, let rows) = view?.screen { rows } else { [] }
    }

    private static func emptied(_ view: TrackListView?) -> Bool {
        if case .empty = view?.screen { true } else { false }
    }

    private static func waits(_ view: TrackListView?) -> Bool {
        switch view?.screen {
        case nil, .loading: true
        default: false
        }
    }

    private static func failed(_ view: TrackListView?) -> Bool {
        if case .error = view?.screen { true } else { false }
    }

    private var playlistId: String? {
        if case .playlist(let id) = source { id } else { nil }
    }

    // MARK: The page

    @ViewBuilder private func page(_ view: TrackListView?) -> some View {
        if case .error(let message, let retryLabel) = view?.screen {
            WideFailed(title: playlistId == nil ? String(localized: "Songs nicht geladen") : String(localized: "Playlist nicht geladen"),
                       line: message, retry: retryLabel) { model?.retry() }
                .musicPushedChrome()
                .transition(.opacity)
        } else {
            content(view).transition(.opacity)
        }
    }

    private func content(_ view: TrackListView?) -> some View {
        let head = view.flatMap(Self.head(of:)), rows = Self.rows(view)
        return WideDetailPage(head: WideDetailHead(text: words(head), hero: hero(head)),
                              bottomClearance: bottomClearance, rows: rows.map(\.rowKey), holds: holds) {
            if let view, let head { buttons(head, rows, view) } else { PageActionsPlaceholder(fields: placeholderFields).wideShapes() }
        } content: { _ in
            WideOutage(text: view?.outage, margin: 0) { model?.retry() }
            ZStack(alignment: .top) {
                switch view?.screen {
                case .loaded(_, let rows): if let view { songs(rows, view).transition(.opacity) }
                case .empty(let head, let title):
                    WideStatus(symbol: head.kind == .favourites ? "heart" : "music.note.list", title: title, share: WideStatus.list)
                        .transition(.opacity)
                default: WideSongsPlaceholder(numberWidth: WideMetric.numberColumn(count: 0)).wideShapes().transition(.opacity)
                }
            }
            .animation(Theme.reveal, value: head == nil)
        }
    }

    // MARK: Head

    private func words(_ head: TrackListHead?) -> SleeveText {
        // What kind of mix it is stands over its name.
        SleeveText(title: head?.title, over: head?.caption, facts: head?.facts ?? "", bars: isPlaylist ? .plain : .over)
    }

    private var isPlaylist: Bool {
        if case .playlist = source { true } else { false }
    }

    private func hero(_ head: TrackListHead?) -> PageHero {
        if case .playlist(nil) = source { return PageHero(kind: .heart) }
        if let head { return PageHero(images: head.cover, tintKey: head.tintKey, mosaic: head.mosaic) }
        // Until the list has loaded, the tile that opened it knows the cover.
        guard let look = source.route.flatMap({ PageTintMemory.shared.look(for: $0) }), let cover = look.cover else { return PageHero(kind: .loading) }
        return PageHero(images: cover, tintKey: look.tintKey)
    }

    /// As many actions as the loaded page has: a playlist's heart only where the server keeps one (Navidrome does not).
    private var placeholderFields: Int {
        switch source {
        case .playlist(_?): AppCore.shared.session.accounts.rows.first(where: \.active)?.service == .navidrome ? 3 : 4
        case .playlist(nil), .artistTop: 2
        case .mix: 1
        }
    }

    @ViewBuilder private func buttons(_ head: TrackListHead, _ rows: [SongRow], _ view: TrackListView) -> some View {
        let menu = menu(head, rows, view)
        if rows.isEmpty {
            WideNothingToPlay(label: view.playLabel, menu: menu)
        } else {
            let fields = 1 + (head.favourite == nil ? 0 : 1) + (head.download == nil ? 0 : 1) + (menu.isEmpty ? 0 : 1)
            WideDetailActions(actions: actions(head, rows, view, menu), fields: fields, menu: menu)
        }
    }

    private func actions(_ head: TrackListHead, _ rows: [SongRow], _ view: TrackListView, _ menu: [WideAction]) -> PageActions {
        PageActions(playLabel: view.playLabel, play: { model?.playAll(); played() },
                    shuffle: { model?.shuffle(); played() },
                    favourite: head.favourite.map { on in (on: on, toggle: { model?.togglePlaylistHeart() }) },
                    download: head.download.map { state in
                        PageActions.Download(state: state, loaded: rows.count(where: { $0.download == .loaded }), total: rows.count, stops: true) {
                            WideDownload.tapped(state, load: { model?.download() }, remove: { model?.removeDownload() })
                        }
                    },
                    more: menu.isEmpty ? nil : {
                        ActionSheetState.shared.open(ActionSheetRequest(
                            header: .init(title: head.title, line: String(localized: "\(rows.count) Songs"), images: head.cover ?? head.mosaic.first, tintKey: head.tintKey),
                            actions: menu.map(\.sheet)))
                    })
    }

    /// The playlist's menu; what changes it only where the core gives controls.
    private func menu(_ head: TrackListHead, _ rows: [SongRow], _ view: TrackListView) -> [WideAction] {
        guard let playlistId else { return [] }
        var actions: [WideAction] = []
        if !rows.isEmpty {
            actions.append(WideAction(symbol: "forward.end", title: String(localized: "Als Nächstes")) { SwiftlyHaptics.tap(.light); model?.playAllNext() })
            actions.append(WideAction(symbol: "music.note.list", title: String(localized: "Ans Ende der Warteschlange")) { SwiftlyHaptics.tap(.light); model?.addAllToQueue() })
            actions.append(WideAction(symbol: "plus", title: String(localized: "Zu Playlist hinzufügen"), group: 1) { edit.openAdd(.playlist(id: playlistId)) })
        }
        if let controls = view.controls {
            if !rows.isEmpty, !WideMetric.desktop {
                actions.append(WideAction(symbol: "pencil", title: String(localized: "Bearbeiten"), group: 2) { withAnimation(Theme.reveal) { editing = true } })
            }
            actions.append(WideAction(symbol: "textformat", title: String(localized: "Umbenennen"), group: 2) {
                WideNameState.shared.ask(title: controls.renameTitle, button: controls.renameButton, initial: controls.name) { model?.renamePlaylist($0) }
            })
            actions.append(WideAction(symbol: "trash", title: controls.deleteLabel, group: 2, destructive: true) {
                edit.confirm(title: controls.deleteTitle, message: controls.deleteMessage, actionLabel: controls.deleteLabel) { model?.deletePlaylist() }
            })
        }
        return actions
    }

    // MARK: Songs

    /// What a row shows besides its record.
    private struct RowExtra: Hashable {
        let removable: Bool
        let online: Bool
        let width: CGFloat
    }

    private func songs(_ rows: [SongRow], _ view: TrackListView) -> some View {
        let controls = playlistId == nil ? nil : view.controls
        let extra = RowExtra(removable: controls != nil, online: AppCore.shared.session.online, width: WideMetric.numberColumn(count: rows.count))
        return VStack(alignment: .trailing, spacing: 0) {
            if editing { done }
            WideSongList(rows: rows, movable: controls != nil, editing: editing, bottomClearance: bottomClearance, holds: $holds,
                         move: { model?.moveSong(from: $0, to: $1) }, remove: remove) { row in
                StableRow(row: row, extra: AnyHashable(extra)) { row in
                    WideSongRow(song: WideSong(row, number: Int(row.index) + 1), numberWidth: extra.width, actions: actions(row),
                                remove: controls.map { controls in (label: controls.removeLabel, run: { remove(row) }) },
                                identifier: "song-row-\(row.index)") { model?.play(from: Int(row.index)); played() }
                }
                .equatable()
            }
        }
    }

    private static let doneRow: CGFloat = 34   // token-lint: allow template: songs lower while editing

    private var done: some View {
        Button { withAnimation(Theme.reveal) { editing = false } } label: {
            Text("Fertig")
                .growing(Theme.listTitleStep)
                .foregroundStyle(Theme.accent)
                .frame(minWidth: SwiftlyTokens.Size.controlHeight, minHeight: Self.doneRow, alignment: .topTrailing)
                .contentShape(Rectangle().inset(by: -SwiftlyTokens.Spacing.sm))
        }
        .buttonStyle(SwiftlyWashPressStyle(.dim))
        .accessibilityIdentifier("playlist-edit-done")
    }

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

    /// The song leaves at once, a note offers the way back to the very place.
    private func remove(_ row: SongRow) {
        model?.removeSong(at: Int(row.index))
        removals.removed(.init(index: Int(row.index), id: row.id, title: row.title), tell: edit) {
            model?.restoreSong(at: $0.index, trackId: $0.id)
        }
    }

    private func played() { AppCore.shared.session.recentChanged() }
}

/// The head of a list without songs: "Abspielen" stands dimmed in its place, and an own playlist can still be renamed or deleted.
private struct WideNothingToPlay: View {
    let label: String
    let menu: [WideAction]
    @State private var place = WideMenuPlace()

    var body: some View {
        Button {} label: { Text(verbatim: label) }
            .buttonStyle(.play())
            .wideOff()
        if !menu.isEmpty {
            Button { WideMenus.page(menu, at: place.frame, edge: .leading) } label: {
                Label { Text("Mehr").growing(Theme.bodyStep) } icon: { Image(icon: "ellipsis", size: WideMetric.toolGlyph) }
            }
            .buttonStyle(SwiftlyChipStyle(selected: false))
            .wideMenuPlace(place)
            .frame(maxWidth: .infinity, alignment: .leading)
        }
    }
}
