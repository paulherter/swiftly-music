import SwiftUI
import SwiftlyDesign
import SwiftlyMusicCore

#if !os(tvOS)
/// Something the library lacks, as a tile of a rail ("Fehlt noch", "Nicht in deiner Bibliothek", "Zuletzt angefragt"):
/// cover (an artist's photo is round), title, quiet line, and in the corner where the request stands. Nothing asked for
/// yet: a plus. The tap opens the page of the title, which carries the button that asks for it.
struct OutsideTile: View {
    let key: String
    let kind: OutsideKind
    let title: String
    let line: String?
    let imageUrl: String?
    let side: CGFloat
    /// The state where the caller already holds it (a row of the requests list); else the item's own.
    var status: RequestStatus?
    var zoomRow = "holen"
    let open: () -> Void
    private let requests = AppCore.shared.session.requests
    @Environment(\.swiftlyZoomPick) private var pick
    /// iPad and Mac: the plus itself asks, without the page.
    @Environment(\.wide) private var wide

    var body: some View {
        let round = kind == .artist
        let state = status ?? requests.status(of: key)
        let route = HolenRoute.route(for: key)
        SwiftlyTile(mode: round ? .person : .square, size: .phone, title: title, subtitle: line, width: side,
                    look: .musicTile,
                    accessibilityLabel: [title, line, RequestMark.word(state)].compactMap { $0 }.joined(separator: ", "),
                    action: { pick?.note(route, row: zoomRow); open() }) {
            OutsideCover(url: imageUrl, side: side, corner: round ? side / 2 : SwiftlyTileMetrics.radius(.square, .phone, width: side), person: round)
                .musicZoomSource(route, row: zoomRow, corner: round ? side / 2 : SwiftlyTileMetrics.radius(.square, .phone, width: side))
        }
        .overlay(alignment: .topLeading) {
            if !round {
                let mark = RequestMark(status: state).padding(SwiftlyTokens.Spacing.xs + 2)
                if wide, state == .idle {
                    Button { SwiftlyHaptics.tap(.light); requests.request(key) } label: {
                        mark.frame(minWidth: SwiftlyTokens.Size.controlHeight, minHeight: SwiftlyTokens.Size.controlHeight, alignment: .topLeading)
                            .contentShape(Rectangle())
                    }
                    .buttonStyle(Theme.PressButton())
                    .musicPointer()
                    .accessibilityLabel(Text(verbatim: requests.part.requestLabel + ", " + title))
                } else { mark.allowsHitTesting(false) }
            }
        }
        .musicPointer()
    }
}
#endif

/// The capsule of a request's state, on the plate of the Player's tile marks: a dot in the state's colour and one short
/// word; a plus while nothing was asked for.
struct RequestMark: View {
    let status: RequestStatus
    /// The core's own words instead of the short one (on the page of the item).
    var words: String?

    var body: some View {
        HStack(spacing: SwiftlyTokens.Spacing.xs) {
            if let word = words ?? Self.word(status) {
                Circle().fill(Self.dot(status)).frame(width: SwiftlyTokens.Spacing.xs + 2, height: SwiftlyTokens.Spacing.xs + 2)
                Text(verbatim: word).partText(SwiftlyTokens.TypeScale.captionStrong).lineLimit(1)
            } else {
                Image(icon: "plus", size: 13).partFont(SwiftlyTokens.TypeScale.captionStrong)
            }
        }
        .modifier(SwiftlyTileBadgePlate(factor: 1))
        .musicParts()
        .accessibilityHidden(true)
    }

    static func word(_ status: RequestStatus) -> String? {
        switch status {
        case .idle, .quotaReached: nil
        case .sending, .approved, .askedByOther: String(localized: "angefragt")
        case .pending: String(localized: "wartet")
        case .processing, .partiallyAvailable: String(localized: "lädt")
        case .available: String(localized: "fertig")
        case .declined: String(localized: "abgelehnt")
        case .failed: String(localized: "fehlgeschlagen")
        }
    }

    static func dot(_ status: RequestStatus) -> Color {
        switch status {
        case .pending, .sending, .approved, .askedByOther, .quotaReached: Theme.warning
        case .processing, .partiallyAvailable: Theme.accent
        case .idle, .available: Theme.font
        case .declined, .failed: Theme.error
        }
    }
}

#if !os(tvOS)
/// A rail of things outside the library: heading (with "Alle ›" where a page lists more), tiles.
struct OutsideRail<Tiles: View>: View {
    let title: String
    var all: (() -> Void)?
    @ViewBuilder let tiles: Tiles
    @Environment(\.horizontalSizeClass) private var sizeClass

    var body: some View {
        let margin = Theme.margin(wide: Theme.isWide(sizeClass))
        VStack(alignment: .leading, spacing: StartMetric.titleToTiles) {
            MusicRailHeader(title: title, all: all)
                // The same row with and without "Alle", as every rail of Start.
                .frame(minHeight: SwiftlyRailTheme.linkRowHeight)
                .padding(.horizontal, margin)
            ScrollView(.horizontal, showsIndicators: false) {
                LazyHStack(alignment: .top, spacing: Theme.tileSpacing) { tiles }
                    .padding(.horizontal, margin)
            }
        }
    }
}
#endif
