import SwiftUI
import SwiftlyDesign
import SwiftlyMusicCore

/// **Geladen on `DownloadedModel`**: the albums and playlists kept on this device, with what they take. Rows are the
/// library's rows, mark included (an unfinished download says how far it is in the row's line); a tap opens the album or playlist, a swipe to the left ("Entfernen") takes it off the device
/// through the core's one remove intent after the sheet asked; the row springs shut until the answer. The core decides loading / list / empty and words
/// every text; the host formats the size. "Alles entfernen" stays on the account page.
struct DownloadedScreen: View {
    let bottomClearance: CGFloat
    let back: () -> Void

    @State private var model: DownloadedModel?
    /// The row whose download goes: the swipe asks first (`RemoveDownloadSheet`), nothing is thrown away unasked.
    @State private var removing: EntityRow?
    @State private var removeAsked = false
    @Environment(\.musicPush) private var push
    @Environment(\.horizontalSizeClass) private var sizeClass
    @Environment(\.swiftlyZoomPick) private var pick

    var body: some View {
        let view = model?.view
        ScrollView {
            LazyVStack(alignment: .leading, spacing: 0) {
                if let view, case .loaded = view.screen {
                    Text(verbatim: [view.songs, Self.size(view.usedBytes)].joined(separator: " · "))
                        .growing(13).monospacedDigit()   // token-lint: allow quiet line under the page title
                        .foregroundStyle(Theme.fontQuiet)
                        .padding(.horizontal, Theme.edgeSpacing)
                    if view.sortChoices.count > 1 { sortMenu(view) }
                }
                // One over the other, so the placeholder fades out under the rows.
                ZStack(alignment: .top) { content(view) }
                    .animation(Theme.reveal, value: Self.loads(view))
                    .padding(.top, 12)   // token-lint: allow title to list
            }
            .musicReadColumn(wide: Theme.isWide(sizeClass))
            .padding(.bottom, bottomClearance)
        }
        .musicSubpage(view?.title ?? String(localized: "Geladen"), back: back)
        .background(Theme.reason.ignoresSafeArea())
        .overlay(alignment: .topTrailing) {
            RemoveDownloadSheet(opened: $removeAsked, state: .loaded,
                                subject: removing?.route == .playlist(id: RemoveDownloadSheet.Subject.singleSongsID) ? .songs
                                    : removing?.kind == .playlist ? .playlist : .album) {
                if let removing { model?.remove(key: removing.key) }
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

    @ViewBuilder
    private func content(_ view: DownloadedView?) -> some View {
        switch view?.screen {
        case nil, .loading:
            RowsPlaceholder(round: false).transition(.opacity)
        case .loaded(let rows):
            LazyVStack(spacing: 0) {
                ForEach(rows, id: \.key) { row in
                    SongSwipeRow(trailing: removeAct(row), onTap: { pick?.note(row.route, row: "list"); row.open(push: push) }) {
                        EntityLine(title: row.title, line: row.line, downloaded: row.downloaded) {
                            EntityArt(row: row, side: LibraryMetric.entityCover)
                                .musicZoomSource(row.route, row: "list", corner: Theme.cornerSmall, images: row.images, tintKey: row.tintKey)
                        }
                    }
                    .collectionMenu(row.route, shape: .small, place: "list", download: row.download)
                    .musicPointer()
                    .accessibilityElement(children: .ignore)
                    .accessibilityLabel(Text(verbatim: [row.title, row.line].compactMap { $0 }.joined(separator: ", ")))
                    .accessibilityAddTraits(.isButton)
                    .accessibilityAction { row.open(push: push) }
                    .accessibilityAction(named: Text("Entfernen")) { removeAct(row).run() }
                }
            }
            // A removed row's gap closes in one move, as in a playlist. Only the count: a new order stays still.
            .animation(Motion.noticeMove, value: rows.count)
            .transition(.opacity)
        case .empty(let title, _):
            PageMessage(title: title, symbol: "tray.and.arrow.down").transition(.opacity)
        }
    }

    private static func loads(_ view: DownloadedView?) -> Bool {
        switch view?.screen {
        case nil, .loading: true
        default: false
        }
    }

    @Environment(\.musicSelect) private var select

    /// Swipe left: the album or playlist leaves this iPhone (the server keeps it); the row slides out with the finger.
    private func removeAct(_ row: EntityRow) -> SwipeAct {
        SwipeAct(symbol: "trash", label: "Entfernen", color: Theme.error, destructive: true) {
            removing = row
            removeAsked = true
        }
    }

    private func sortMenu(_ view: DownloadedView) -> some View {
        let label = view.sortChoices.first(where: \.selected)?.label ?? ""
        return SwiftlyChip(label, icon: Image(icon: "arrow.up.arrow.down", size: 16)) {
            select(SelectionRequest(title: String(localized: "Sortieren"),
                                    entries: view.sortChoices.enumerated().map { .init(id: $0.offset, label: $0.element.label, selected: $0.element.selected) },
                                    select: { model?.setSort(view.sortChoices[$0].sort) }))
        }
        .musicParts()
        .accessibilityLabel(Text(verbatim: String(localized: "Sortieren") + ": " + label))
        .padding(.horizontal, Theme.edgeSpacing)
        .padding(.top, SwiftlyTokens.Spacing.md)
    }

    private static func size(_ bytes: UInt64) -> String {
        ByteCountFormatter.string(fromByteCount: Int64(clamping: bytes), countStyle: .file)
    }
}
