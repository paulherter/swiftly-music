import SwiftlyDesign
import SwiftlyMusicCore
import SwiftUI

/// **Geladen on iPad and Mac**: what lies on this device as tiles, on the same `DownloadedModel` as the phone's page. What still
/// loads stands first with its ring, songs loaded one by one always last.
struct WideDownloadedPage: View {
    let bottomClearance: CGFloat

    @State private var model: DownloadedModel?
    @Environment(\.musicPush) private var push

    var body: some View {
        let view = model?.view
        let rows = Self.rows(view)
        Group {
            if let view, !rows.isEmpty {
                WideListPage(title: view.title, count: [view.songs, Self.size(view.usedBytes)].joined(separator: " · "),
                             tintKeys: rows.prefix(8).compactMap(\.tintKey), bottomClearance: bottomClearance) {   // token-lint: allow count
                    if view.sortChoices.count > 1 {
                        WideChipMenu(symbol: "arrow.up.arrow.down", word: view.sortChoices.first(where: \.selected)?.label ?? "",
                                     about: String(localized: "Sortieren"),
                                     choices: view.sortChoices.map { .init(label: $0.label, selected: $0.selected) }) { model?.setSort(view.sortChoices[$0].sort) }
                    }
                } content: { width in grid(rows, width: width) }
            } else {
                WideListPage(title: view?.title ?? String(localized: "Geladen"), tintKeys: WideStartPage.glow, bottomClearance: bottomClearance) { width in
                    WideWait(waits: Self.loads(view)) {
                        if case .empty(let title, _) = view?.screen { WideStatus(symbol: "tray.and.arrow.down", title: title) }
                    } shapes: { WideGridPlaceholder(width: width) }
                }
            }
        }
        .task {
            // Built once; on reappear only observing restarts.
            if model == nil {
                let made = AppCore.shared.session.downloadedModel()
                model = made
                await made.start()
            }
            await model?.observe()
        }
    }

    private static func loads(_ view: DownloadedView?) -> Bool {
        switch view?.screen {
        case nil, .loading: true
        default: false
        }
    }

    /// The core's order, but what still loads (or failed to) in front and the single songs at the end.
    private static func rows(_ view: DownloadedView?) -> [EntityRow] {
        guard case .loaded(let rows) = view?.screen else { return [] }
        func rank(_ row: EntityRow) -> Int { row.key == WideDownloadedTile.singles ? 2 : row.download == .loaded || row.downloaded ? 1 : 0 }
        return (0 ... 2).flatMap { place in rows.filter { rank($0) == place } }
    }

    private func grid(_ rows: [EntityRow], width: CGFloat) -> some View {
        WideGrid(items: rows, id: \.key, width: width) { row, side in
            StableRow(row: row, extra: AnyHashable(side)) { row in
                WideDownloadedTile(row: row, side: side, open: { open(row) }) {
                    if row.download.isUnderway { model?.remove(key: row.key) } else { WideDownload.ask { model?.remove(key: row.key) } }
                }
            }
            .equatable()
        }
        // A removed tile's gap closes in one move. Only the count: a new order stays still.
        .animation(Motion.noticeMove, value: rows.count)
    }

    /// A failed one tries again, everything else opens its page.
    private func open(_ row: EntityRow) {
        if row.download == .failed { WideDownloadAgain.run(row) }
        else if WideDownloadedTile.isHeart(row) { push(.favourites) }
        else { row.open(push: push) }
    }

    private static func size(_ bytes: UInt64) -> String {
        ByteCountFormatter.string(fromByteCount: Int64(clamping: bytes), countStyle: .file)
    }
}

/// One tile of Geladen, with the state of its download over the cover.
private struct WideDownloadedTile: View {
    let row: EntityRow
    let side: CGFloat
    let open: () -> Void
    let remove: () -> Void
    @Environment(\.musicPush) private var push

    /// The core's key of the songs loaded one by one.
    static let singles = "playlist:swiftly-songs"
    /// Lieblingssongs, by the core's id for them.
    static func isHeart(_ row: EntityRow) -> Bool { row.id == WideDownloadAgain.favourites }
    private var route: MusicRoute? { Self.isHeart(row) ? .favourites : row.route }

    private static let disc: CGFloat = 34    // token-lint: allow template: disc behind the ring
    private static let ring: CGFloat = 20    // token-lint: allow template: ring
    private static let inset: CGFloat = 6    // token-lint: allow template: disc from the cover's corner
    private static let dark = 0.8            // token-lint: allow template: disc behind the ring

    var body: some View {
        MusicTile(images: row.images, tintKey: row.tintKey, title: row.title, line: line, side: side, zoom: failed ? nil : route, zoomRow: "list",
                  action: open, heart: Self.isHeart(row), downloaded: row.downloaded)
            .overlay(alignment: .top) { if row.key == Self.singles { singles } }
            .overlay(alignment: .topTrailing) { if !row.downloaded { state } }
            .swiftlyPressMenu(shape: .tile) {
                if let route, WidePlay.plays(route) {
                    SwiftlyMenuEntry(Text("Abspielen"), symbol: "play.fill") { WidePlay.start(route, push: push) }
                }
                if !Self.isHeart(row), row.key != Self.singles {
                    SwiftlyMenuEntry(Text("Zu Playlist hinzufügen"), symbol: "plus") {
                        AppCore.shared.session.playlistEditModel().openAdd(row.kind == .album ? .album(id: row.id) : .playlist(id: row.id))
                    }
                }
                Divider()
                SwiftlyMenuEntry(row.download.isUnderway ? Text("Download stoppen") : Text("Download entfernen"),
                                 symbol: row.download.isUnderway ? "stop.circle" : "trash", destructive: !row.download.isUnderway) { remove() }
            }
            .modifier(WidePlayable(route: failed ? nil : route, side: side))
            .accessibilityHint(failed ? Text("Laden fehlgeschlagen, erneut versuchen") : Text(verbatim: ""))
    }

    private var failed: Bool { row.download == .failed }

    private var line: String? {
        switch row.download {
        case .waiting: String(localized: "Wartet")
        case .failed: row.kind == .album ? String(localized: "Album nicht geladen") : String(localized: "Playlist nicht geladen")
        default: row.line   // "3 von 12 Songs" while it loads
        }
    }

    @ViewBuilder private var state: some View {
        if failed || row.download.isUnderway {
            ZStack {
                if failed {
                    Image(icon: "exclamationmark.circle", size: Self.ring).font(.app(size: Self.ring)).foregroundStyle(Theme.error)
                } else {
                    DownloadRingMark(state: row.download, size: Self.ring)
                }
            }
            .frame(width: Self.disc, height: Self.disc)
            .background(Theme.reason.opacity(Self.dark), in: Circle())
            .padding(Self.inset)
            .allowsHitTesting(false)
            .accessibilityHidden(true)   // the line says it
        }
    }

    /// The single songs have no cover of their own.
    private var singles: some View {
        let glyph = (side * SleeveMetric.glyph / SleeveMetric.cover).rounded()
        return Theme.area
            .overlay { Image(icon: "music.note.list", size: glyph).font(.app(size: glyph)).foregroundStyle(Theme.fontQuiet) }
            .frame(width: side, height: side)
            .clipShape(RoundedRectangle(cornerRadius: SwiftlyTileMetrics.radius(.square, .phone, width: side), style: .continuous))
            .allowsHitTesting(false)
            .accessibilityHidden(true)
    }
}

/// Asks for a failed download once more: the page's own model loads and takes the one intent, as from its button.
@MainActor
private enum WideDownloadAgain {
    static func run(_ row: EntityRow) {
        SwiftlyHaptics.tap(.light)
        let session = AppCore.shared.session, id = row.id
        AlbumOpen.queueUp("download \(row.key)") {
            if row.kind == .album {
                let model = session.albumModel(albumId: id)
                let watch = Task { await model.observe() }
                defer { watch.cancel() }
                await model.start()
                return await wait(late: String(localized: "Album nicht geladen")) {
                    if case .loaded = model.view.screen { model.download(); return .done }
                    if case .error(let message, _) = model.view.screen { return .failed(message) }
                    return .loads
                }
            }
            let model = session.playlistModel(playlistId: id == favourites ? nil : id)
            let watch = Task { await model.observe() }
            defer { watch.cancel() }
            await model.start()
            return await wait {
                if case .loaded = model.view.screen { model.download(); return .done }
                if case .error(let message, _) = model.view.screen { return .failed(message) }
                return .loads
            }
        }
    }

    /// The core's id of Lieblingssongs among the downloads.
    static let favourites = "favourites"
    private enum Stand { case loads, done, failed(String) }

    /// `nil`: it runs, or the user went on to something else.
    private static func wait(late: String = String(localized: "Playlist nicht geladen"), _ look: @MainActor () -> Stand) async -> String? {
        let deadline = ContinuousClock.now + .seconds(25)   // token-lint: allow load timeout, as the long-press menu
        while ContinuousClock.now < deadline, !Task.isCancelled {
            switch look() {
            case .done: return nil
            case .failed(let message): return message
            case .loads: try? await Task.sleep(for: .milliseconds(40))   // token-lint: allow load poll
            }
        }
        return Task.isCancelled ? nil : late
    }
}
