import SwiftUI
import SwiftlyDesign
import SwiftlyMusicCore

/// **"Zu Playlist hinzufügen" on Apple TV**: the playlists that may be changed, and the question when the song is in one
/// already. Every step and most words are the core's (`PlaylistEditModel`); there is no new playlist from the couch.
///
/// Attached twice, at the root and in the player, because a cover opens only from the one in front. `front`: this one shows it.
struct MusicTVPlaylistPick: View {
    let model: PlaylistEditModel
    let front: Bool

    private enum Page: Equatable {
        case loading
        case rows(title: String, rows: [PickerRow])
        case question(id: String, message: String, confirm: String)
    }

    /// What stands while the core works on the choice and while the cover leaves.
    @State private var held: Page?

    private var page: Page? {
        switch model.view.screen {
        case .loading: .loading
        case .picker(let title, _, let rows): .rows(title: title, rows: rows)
        case .alreadyIn(let id, _, let message, let confirm): .question(id: id, message: message, confirm: confirm)
        case .saving: held
        default: nil
        }
    }

    private var saves: Bool { if case .saving = model.view.screen { true } else { false } }

    var body: some View {
        Color.clear
            .musicTVCover(opened: Binding(get: { front && page != nil }, set: { if !$0, page != nil { model.close() } })) {
                switch page ?? held {
                case .question(let id, let message, let confirm):
                    MusicTVPanelQuestion(title: String(localized: "Schon in der Playlist"), text: message, confirm: confirm,
                                    cancel: { model.close() }, run: { if !saves { model.addAnyway(id) } })
                case .rows(let title, let rows): picker(title, rows)
                case .loading, nil: picker(String(localized: "Zu Playlist hinzufügen"), nil)
                }
            }
            .onChange(of: page) { _, now in if let now { held = now } }
    }

    /// One panel for both: the rows come into the panel that already stands.
    private func picker(_ title: String, _ rows: [PickerRow]?) -> some View {
        MusicTVPanel(width: MusicTVSpec.panelWidth) {
            VStack(alignment: .leading, spacing: 0) {
                Text(verbatim: title)
                    .font(MusicTVType.pickTitle)
                    .foregroundStyle(Theme.font)
                    .lineLimit(1)
                    .accessibilityAddTraits(.isHeader)
                    .padding(.horizontal, MusicTVSpec.panelInset)
                    .frame(height: MusicTVSpec.pickHead)
                MusicTVPickRows(rows: rows, close: { model.close() }) { if !saves { model.addTo($0) } }
            }
            .frame(height: MusicTVSpec.pickHeight, alignment: .top)
        }
    }
}

private struct MusicTVPickRows: View {
    /// `nil` while the core loads them.
    let rows: [PickerRow]?
    let close: () -> Void
    let choose: (String) -> Void
    @FocusState private var focus: String?

    var body: some View {
        Group {
            if let rows, rows.isEmpty {
                // Something has to hold the focus here too.
                MusicTVStatus(mode: .empty, symbol: "music.note.list", title: String(localized: "Hier ist noch nichts"), button: String(localized: "Abbrechen"), perform: close)
            } else if let rows {
                ScrollView(.vertical) {
                    LazyVStack(spacing: MusicTVSpec.pickRowGap) {
                        ForEach(rows, id: \.id) { row in
                            Button { choose(row.id) } label: { line(row) }
                                .buttonStyle(.tvRow(tall: true))
                                .focused($focus, equals: row.id)
                        }
                    }
                    .padding(.horizontal, MusicTVSpec.pickInset)
                    .padding(.vertical, SwiftlyTokens.TV.Spacing.xs)
                }
                .scrollIndicators(.hidden)
                .focusSection()
                .defaultFocus($focus, rows.first?.id, priority: .userInitiated)
                .transition(.opacity)
            } else {
                // Holds the focus until the rows are there, so Menu still closes the panel.
                placeholder
                    .focusable()
                    .focused($focus, equals: Self.waits)
                    .transition(.opacity)
            }
        }
        .frame(maxHeight: .infinity, alignment: .top)
        .animation(Theme.motion(SwiftlyMotion.standard), value: rows == nil)
        .task(id: rows == nil) {
            guard rows?.isEmpty != true else { return }
            let place = rows == nil ? Self.waits : rows?.first?.id
            await swiftlyTakeFocus(free: { focus == nil || (focus == Self.waits && place != Self.waits) }) { focus = place }
        }
    }

    private static let waits = "waits"

    private func line(_ row: PickerRow) -> some View {
        HStack(spacing: SwiftlyTokens.TV.Spacing.md) {
            Group {
                if row.cover == nil { MusicTVNoCover(side: MusicTVSpec.pickCover) } else {
                    CoverImage(urls: row.cover, tintKey: nil, side: MusicTVSpec.pickCover)
                }
            }
            .clipShape(RoundedRectangle(cornerRadius: SwiftlyTVLook.rowCover, style: .continuous))
            VStack(alignment: .leading, spacing: 0) {
                Text(verbatim: row.name).font(MusicTVType.pickRowTitle)
                if let words = row.line { Text(verbatim: words).font(MusicTVType.meta).opacity(MusicTVSpec.onGroundQuiet) }
            }
            .lineLimit(1)
            Spacer(minLength: 0)
        }
        .padding(.horizontal, MusicTVSpec.pickInset)
        .frame(height: MusicTVSpec.pickRow)
        .contentShape(Rectangle())
        .accessibilityElement(children: .combine)
    }

    private var placeholder: some View {
        VStack(alignment: .leading, spacing: MusicTVSpec.pickRowGap) {
            ForEach(0 ..< 6, id: \.self) { _ in
                HStack(spacing: SwiftlyTokens.TV.Spacing.md) {
                    SwiftlySkeleton(corner: SwiftlyTVLook.rowCover, fill: Theme.raised).frame(width: MusicTVSpec.pickCover, height: MusicTVSpec.pickCover)
                    SwiftlySkeletonBar(width: MusicTVSpec.panelWidth / 3, height: SwiftlyTokens.TV.Spacing.md)
                }
                .padding(.horizontal, MusicTVSpec.pickInset)
                .frame(height: MusicTVSpec.pickRow)
            }
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .padding(.horizontal, MusicTVSpec.pickInset)
        .padding(.vertical, SwiftlyTokens.TV.Spacing.xs)
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(Text("Lädt"))
    }
}

extension View {
    /// The core's answer to a change of a playlist becomes the short note; at the root, once.
    func followsPlaylistEdits(_ model: PlaylistEditModel) -> some View {
        task { await model.observe() }
            .onChange(of: model.view.screen) { _, screen in
                switch screen {
                case .done(let message), .offline(let message), .failed(let message):
                    model.show(message)
                    model.close()
                default: break
                }
            }
    }
}
