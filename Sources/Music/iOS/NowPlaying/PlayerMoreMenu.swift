import SwiftUI
import SwiftlyDesign
import SwiftlyMusicCore

/// The player's own sheets: what "…" offers, and the sleep timer.
enum PlayerMenu: Equatable { case more, sleep }

/// **Both sheets over the open player**, on the Player's sheet part. A row closes its sheet first and acts once the card is
/// gone, so two motions never share the frames.
struct PlayerSheets: View {
    let sheet: SheetState
    let now: NowPlayingSource
    @Binding var menu: PlayerMenu?
    /// What the chosen row does, once the card has left.
    @State private var next: (() -> Void)?
    /// The equalizer as a large sheet over the player: the same page Wiedergabe opens, and the music goes on under it.
    @State private var equalizer: EqualizerPlace?
    @Environment(\.musicPush) private var push

    private struct EqualizerPlace: Identifiable { let id = UUID() }

    var body: some View {
        ZStack {
            Color.clear
                .allowsHitTesting(false)
                .swiftlySheet(opened: opened(.more), onGone: gone) {
                    PlayerMoreSheet(now: now, close: { menu = nil }, choose: { action in
                        next = action
                        menu = nil
                    }, sleep: { menu = .sleep }, equalizer: { equalizer = EqualizerPlace() }, leave: leave)
                }
            Color.clear
                .allowsHitTesting(false)
                .swiftlySheet(opened: opened(.sleep)) {
                    SleepSheet(now: now) { menu = nil }
                }
        }
        .ignoresSafeArea()
        .swiftlySystemSheet(item: $equalizer) { _ in
            NavigationStack { EqualizerScreen() }
                .environment(\.placeClose, PlaceClose { equalizer = nil })
                .dynamicTypeSize(...DynamicTypeSize.accessibility1)
                .preferredColorScheme(.dark)
                .presentationDetents([.large])
                .presentationBackground(Theme.reason)
                .presentationCornerRadius(Theme.cornerSheet)
        }
    }

    private func opened(_ one: PlayerMenu) -> Binding<Bool> {
        Binding(get: { menu == one }, set: { if !$0, menu == one { menu = nil } })
    }

    private func gone() {
        let action = next
        next = nil
        action?()
    }

    /// A page opens once the player is down.
    private func leave(_ route: MusicRoute) {
        sheet.send(.close)
        sheet.whenClosed { push(route) }
    }
}

/// "…": the song on top, then what can be done with it. A row that leads nowhere is not there.
private struct PlayerMoreSheet: View {
    let now: NowPlayingSource
    let close: () -> Void
    let choose: (@escaping () -> Void) -> Void
    let sleep: () -> Void
    let equalizer: () -> Void
    let leave: (MusicRoute) -> Void

    private struct Row {
        let icon: String
        let title: Text
        var value: Text?
        let perform: () -> Void
    }

    private var artists: [(id: String, name: String)] {
        let known = now.artists.compactMap { artist in artist.id.map { (id: $0, name: artist.name) } }
        if known.isEmpty, let id = now.artistId, !now.artist.isEmpty { return [(id: id, name: now.artist)] }
        return known
    }

    private var rows: [Row] {
        var rows: [Row] = []
        if !now.id.isEmpty {
            let id = now.id
            rows.append(Row(icon: "plus", title: Text("Zu Playlist hinzufügen")) { AppCore.shared.session.playlistEditModel().openAdd(.songs(ids: [id])) })
        }
        if let mix = now.onSongMix() {
            rows.append(Row(icon: "shuffle", title: Text("Mix zu diesem Song")) { mix() })
        }
        if let state = now.download() {
            let load = DownloadAction(state: state, load: now.onDownload, remove: now.onRemoveDownload)
            rows.append(Row(icon: load.symbol, title: Text(verbatim: load.label)) { load.run() })
        }
        if let album = now.albumId {
            rows.append(Row(icon: "square.stack", title: Text("Zum Album")) { leave(.album(id: album)) })
        }
        for artist in artists {
            rows.append(Row(icon: "person", title: Text("Zu \(artist.name)")) { leave(.artist(id: artist.id)) })
        }
        if let menu = now.sleepMenu() {
            rows.append(Row(icon: "moon", title: Text("Einschlaf-Timer"), value: SleepWords.value(now, menu).map { Text(verbatim: $0) }, perform: sleep))
        }
        rows.append(Row(icon: "slider.horizontal.3", title: Text("Equalizer"),
                        value: Text(verbatim: EqualizerScreen.presetName(AppCore.shared.session.settings.part.eqPreset)), perform: equalizer))
        return rows
    }

    var body: some View {
        VStack(spacing: 0) {
            head
            if now.sleep.endsAt != nil {
                TimelineView(.periodic(from: .now, by: 1)) { _ in list }
            } else {
                list
            }
            SwiftlySheetEnd(perform: close)
        }
    }

    private var list: some View {
        VStack(spacing: 0) {
            ForEach(Array(rows.enumerated()), id: \.offset) { at, row in
                if at > 0 { SwiftlySheetLine() }
                SwiftlyRow(.action, icon: Image(icon: row.icon, size: SwiftlyPartsTheme.rowIconSize), title: row.title, value: row.value,
                           look: .musicSheet(), action: { choose(row.perform) })
            }
        }
    }

    private var head: some View {
        HStack(spacing: SwiftlyTokens.Spacing.md) {
            SheetCover(image: now.cover, glyph: 20)   // token-lint: allow glyph of a missing cover in the row size
                .frame(width: SwiftlyTokens.Size.rowCover, height: SwiftlyTokens.Size.rowCover)
                .clipShape(RoundedRectangle(cornerRadius: SwiftlyTokens.Radius.thumb, style: .continuous))
                .accessibilityHidden(true)
            VStack(alignment: .leading, spacing: 2) {   // token-lint: allow title to line, as the media row
                Text(verbatim: now.title).growing(17, .semibold).foregroundStyle(Theme.font)   // token-lint: allow template: head of a sheet
                if !now.artist.isEmpty {
                    Text(verbatim: now.artist).growing(13).foregroundStyle(Theme.fontQuiet)   // token-lint: allow template: head of a sheet
                }
                if let quality = now.quality() {
                    Text(verbatim: quality).growing(13).foregroundStyle(Theme.fontVeryQuiet)   // token-lint: allow template: head of a sheet
                        .accessibilityIdentifier("player-quality")
                }
            }
            .lineLimit(1)
            Spacer(minLength: 0)
        }
        .padding(.horizontal, Theme.edgeSpacing)
        .padding(.top, SwiftlyTokens.Spacing.xs)
        .padding(.bottom, SwiftlyTokens.Spacing.md)
        .accessibilityElement(children: .combine)
        .accessibilityAddTraits(.isHeader)
    }
}

/// The sleep timer: the core's options, the chosen one in the accent with the time left.
private struct SleepSheet: View {
    let now: NowPlayingSource
    let close: () -> Void

    var body: some View {
        let _ = now.sleep   // the chosen option follows the core's part
        VStack(spacing: 0) {
            SwiftlySheetTitle(text: Text("Einschlaf-Timer"))
            if now.sleep.endsAt != nil {
                TimelineView(.periodic(from: .now, by: 1)) { _ in list }
            } else {
                list
            }
            SwiftlySheetEnd(perform: close)
        }
    }

    private var list: some View {
        VStack(spacing: 0) {
            ForEach(Array((now.sleepMenu()?.options ?? []).enumerated()), id: \.offset) { at, option in
                if at > 0 { SwiftlySheetLine() }
                SwiftlyRow(.listEntry, title: Text(verbatim: option.label),
                           value: option.selected ? SleepWords.left(now).map { Text(verbatim: $0) } : nil,
                           selected: option.selected, look: .musicSheet(entry: true, chosen: option.selected), action: {
                    if !option.selected { SwiftlyHaptics.select() }
                    now.onSleep(option.choice)
                    close()
                })
            }
        }
    }
}

/// The sleep timer in words: the time left while it counts, else the chosen option (the core's).
@MainActor
enum SleepWords {
    static func clock(_ now: NowPlayingSource) -> String? {
        now.sleep.endsAt.map { PlayerClock.text(($0 - now.monoNow()).rounded(.up)) }
    }
    static func left(_ now: NowPlayingSource) -> String? {
        clock(now).map { String(localized: "noch \($0)") }
    }
    static func value(_ now: NowPlayingSource, _ menu: SleepMenu) -> String? {
        left(now) ?? menu.options.first { $0.selected }?.label
    }
}
