import SwiftUI
import SwiftlyDesign
import SwiftlyMusicCore

/// What a sheet from below offers: the head of the thing it is about (cover, title, line) or a plain title, then the
/// actions. The part is the Player's sheet (`swiftlySheet`), the rows are its action rows.
struct ActionSheetRequest {
    struct Header {
        let title: String
        var line: String?
        var images: ImageUrls?
        var tintKey: String?
    }

    var header: Header?
    var title: String?
    /// A quiet sentence under the title ("Auf dem Server bleibt alles.").
    var note: String?
    let actions: [SwiftlySheetAction]
    var onClose: @MainActor () -> Void = {}
}

/// Which sheet stands. One for the whole app, drawn by `ActionSheetHost` above the tab bar, the mini player and the player.
@MainActor @Observable
final class ActionSheetState {
    static let shared = ActionSheetState()

    /// Kept while the card slides out, so its rows do not vanish on the way.
    private(set) var request: ActionSheetRequest?
    private(set) var opened = false

    func open(_ new: ActionSheetRequest) {
        if opened { request?.onClose() }
        request = new
        opened = true
    }

    func close() {
        guard opened else { return }
        opened = false
        request?.onClose()
    }
}

/// Draws the one sheet; attached once (`PlaylistEditHost`).
struct ActionSheetHost: View {
    private let state = ActionSheetState.shared

    var body: some View {
        Color.clear
            .allowsHitTesting(false)
            .swiftlySheet(opened: Binding(get: { state.opened }, set: { if !$0 { state.close() } })) {
                if let request = state.request { ActionSheetContent(request: request) { state.close() } }
            }
            .ignoresSafeArea()
    }
}

private struct ActionSheetContent: View {
    let request: ActionSheetRequest
    let close: () -> Void

    var body: some View {
        VStack(spacing: 0) {
            if let header = request.header {
                head(header)
            } else if let title = request.title {
                SwiftlySheetTitle(text: Text(verbatim: title), lines: 2)
            }
            if let note = request.note {
                Text(verbatim: note)
                    .growing(Theme.captionDefaultStep)
                    .foregroundStyle(Theme.fontQuiet)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .padding(.horizontal, Theme.edgeSpacing)
                    .padding(.bottom, SwiftlyTokens.Spacing.md)
            }
            ForEach(Array(request.actions.enumerated()), id: \.offset) { at, action in
                if at > 0 { SwiftlySheetLine() }
                SwiftlyRow(action.cautionary ? .destructive : .action, icon: Image(icon: action.symbol, size: SwiftlyPartsTheme.rowIconSize),
                           title: action.title, look: MusicPartsA.rowLook, action: {
                    close()
                    action.perform()
                })
            }
            SwiftlySheetEnd(perform: close)
        }
    }

    private func head(_ header: ActionSheetRequest.Header) -> some View {
        HStack(spacing: SwiftlyTokens.Spacing.md) {
            CoverImage(urls: header.images, tintKey: header.tintKey, side: SwiftlyTokens.Size.rowCover)
                .clipShape(RoundedRectangle(cornerRadius: SwiftlyTokens.Radius.thumb, style: .continuous))
                .accessibilityHidden(true)
            VStack(alignment: .leading, spacing: 2) {   // token-lint: allow title to line, as the media row
                Text(verbatim: header.title).growing(Theme.categoryLargeStep).foregroundStyle(Theme.font)
                if let line = header.line {
                    Text(verbatim: line).growing(Theme.captionDefaultStep).foregroundStyle(Theme.fontQuiet)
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

/// **The way to an artist from a line of names**: one artist with a page opens at once, several open the sheet "Künstler".
@MainActor
enum ArtistPick {
    static func reachable(_ artists: [ArtistRef]) -> [ArtistRef] { artists.filter { $0.id != nil } }

    static func open(_ artists: [ArtistRef], push: @escaping @MainActor (String) -> Void) {
        let known = reachable(artists)
        if known.count == 1, let id = known[0].id { push(id); return }
        guard known.count > 1 else { return }
        ActionSheetState.shared.open(ActionSheetRequest(title: String(localized: "Künstler"), actions: known.map { artist in
            SwiftlySheetAction(symbol: "person", title: Text(verbatim: artist.name)) { if let id = artist.id { push(id) } }
        }))
    }
}
