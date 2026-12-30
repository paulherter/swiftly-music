import SwiftUI
import SwiftlyDesign
import SwiftlyMusicCore

/// **"Anfragen"**: what the account asked the Engine for, sorted by the core; where each stands is the capsule at the end
/// of its row. Who may decide finds "Verwaltung" on top while something waits. The core follows the requests while the
/// page is open.
struct FetchingScreen: View {
    let bottomClearance: CGFloat
    let back: () -> Void

    @Environment(\.musicPush) private var push
    @Environment(\.sectionActive) private var sectionActive
    @Environment(\.horizontalSizeClass) private var sizeClass
    private let requests = AppCore.shared.session.requests

    var body: some View {
        let part = requests.part
        ScrollView {
            LazyVStack(alignment: .leading, spacing: 0) {
                switch part.lists {
                case .loading:
                    RowsPlaceholder()
                case .error(let text, let retry):
                    LoadFailed(title: String(localized: "Server ist abgetaucht"), line: text, retry: retry, action: { requests.refresh() })
                case .loaded(let mine, let waiting):
                    if !waiting.isEmpty {
                        Button { push(.approvals) } label: {
                            EntityLine(title: String(localized: "Verwaltung"), line: String(localized: "\(waiting.count) wartet auf Freigabe")) {
                                ZStack {
                                    Theme.area
                                    Image(icon: "checkmark", size: 24).font(Theme.glyphTile).foregroundStyle(Theme.font)
                                }
                                .clipShape(RoundedRectangle(cornerRadius: Theme.cornerSmall, style: .continuous))
                            }
                        }
                        .buttonStyle(Theme.PressRow())
                    }
                    if mine.isEmpty && waiting.isEmpty {
                        PageMessage(title: String(localized: "Hier ist noch nichts"), symbol: "magnifyingglass")
                    }
                    ForEach(mine, id: \.id) { row in
                        MineRow(row: row)
                    }
                }
            }
            .musicReadColumn(wide: Theme.isWide(sizeClass))
            .padding(.bottom, bottomClearance)
        }
        .scrollIndicators(.hidden)
        .musicSubpage(String(localized: "Anfragen (Bereich)"), back: back)
        .background(Theme.reason.ignoresSafeArea())
        .requestNotice()
        .animation(Motion.noticeMove, value: rowIds(part))
        .followsRequests(sectionActive)
    }

    private func rowIds(_ part: RequestsPart) -> [String] {
        if case .loaded(let mine, _) = part.lists { mine.map(\.id) } else { [] }
    }
}

/// One own request. A tap opens its page; a song has none, there it asks again after a no or a failure. Swipe left takes a
/// request back that still waits.
private struct MineRow: View {
    let row: RequestRow
    @Environment(\.musicPush) private var push
    @Environment(\.musicSearchFor) private var searchFor
    private let requests = AppCore.shared.session.requests

    var body: some View {
        let page = HolenRoute.route(for: row.key)
        let line = RequestLine(row: row, zoom: page) { RequestTag(status: row.status, word: row.label, percent: row.percent) }
        VStack(alignment: .leading, spacing: 0) {
            if page != nil || row.canRetry || row.canWithdraw {
                SongSwipeRow(trailing: withdrawAct, onTap: {
                    if let page { push(page) } else if row.canRetry { SwiftlyHaptics.tap(.light); requests.request(row.key) }
                }) { line }
            } else {
                // A song on its way: nothing to do, so nothing that looks like a button.
                line
            }
            if let album = row.albumSearch {
                SwiftlyChip(album.label, icon: Image(icon: "magnifyingglass", size: 16)) { searchFor(album.term) }
                    .musicParts()
                    .modifier(UnderRequestWords())
            }
        }
        .disabled(row.busy)
        .opacity(row.busy ? 0.5 : 1)   // token-lint: allow while the answer goes out
    }

    /// It does not slide out: the core takes the row away once the Engine has answered.
    private var withdrawAct: SwipeAct? {
        guard row.canWithdraw else { return nil }
        return SwipeAct(symbol: "arrow.uturn.backward", label: LocalizedStringKey(requests.part.withdrawLabel), color: Theme.error,
                        destructive: true) { requests.withdraw(id: row.id) }
    }
}

/// **"Verwaltung"**: the requests that wait for a yes, each with "Freigeben" and "Ablehnen". Without the person's name.
struct ApprovalsScreen: View {
    let bottomClearance: CGFloat
    let back: () -> Void

    @Environment(\.sectionActive) private var sectionActive
    @Environment(\.horizontalSizeClass) private var sizeClass
    /// The request "Ablehnen" was pressed on; it stays while the sheet slides out.
    @State private var declining: RequestRow?
    @State private var declineAsked = false
    private let requests = AppCore.shared.session.requests

    private var waiting: [RequestRow] {
        if case .loaded(_, let waiting) = requests.part.lists { waiting } else { [] }
    }

    var body: some View {
        let part = requests.part
        ScrollView {
            LazyVStack(alignment: .leading, spacing: 0) {
                switch part.lists {
                case .loading: RowsPlaceholder()
                case .error(let text, let retry):
                    LoadFailed(title: String(localized: "Server ist abgetaucht"), line: text, retry: retry, action: { requests.refresh() })
                case .loaded(_, let waiting) where waiting.isEmpty:
                    PageMessage(title: String(localized: "Alles erledigt"), line: String(localized: "Gerade wartet keine Anfrage."), symbol: "checkmark")
                case .loaded: EmptyView()
                }
                ForEach(waiting, id: \.id) { row in
                    VStack(alignment: .leading, spacing: 0) {
                        RequestLine(row: row, zoom: nil) { EmptyView() }
                        if row.canDecide {
                            HStack(spacing: SwiftlyTokens.Spacing.sm) {
                                SwiftlyChip(part.approveLabel, icon: Image(icon: "checkmark", size: 16)) { SwiftlyHaptics.tap(.light); requests.approve(id: row.id) }
                                SwiftlyChip(part.declineLabel, icon: Image(icon: "xmark", size: 16)) { SwiftlyHaptics.tap(.light); declining = row; declineAsked = true }
                            }
                            .musicParts()
                            .disabled(row.busy)
                            .opacity(row.busy ? 0.5 : 1)   // token-lint: allow while the answer goes out
                            .modifier(UnderRequestWords())
                        }
                    }
                }
            }
            .musicReadColumn(wide: Theme.isWide(sizeClass))
            .padding(.bottom, bottomClearance)
        }
        .scrollIndicators(.hidden)
        .musicSubpage(String(localized: "Verwaltung"), back: back)
        .background(Theme.reason.ignoresSafeArea())
        .requestNotice()
        .overlay(alignment: .topTrailing) {
            // A no cannot be taken back, and the two chips stand close together: ask first, as the Player does.
            ConfirmSheet(opened: $declineAsked, title: String(localized: "Anfrage ablehnen?"),
                         note: String(localized: "Wer sie gestellt hat, sieht nur „Abgelehnt“."),
                         answers: [ConfirmAnswer(symbol: "xmark", text: part.declineLabel, cautionary: true) {
                             if let declining { requests.decline(id: declining.id, reason: nil) }
                         }])
        }
        .animation(Motion.noticeMove, value: waiting.map(\.id))
        .followsRequests(sectionActive)
    }
}

/// Where the chips of a request stand: under its words (margin, cover, gap).
private struct UnderRequestWords: ViewModifier {
    func body(content: Content) -> some View {
        content
            .padding(.leading, Theme.edgeSpacing + LibraryMetric.entityCover + SwiftlyTokens.Spacing.md)
            .padding(.bottom, SwiftlyTokens.Spacing.lg)
    }
}

/// A request as a row: the library's row with a cover lent by the Engine.
struct RequestLine<End: View>: View {
    let row: RequestRow
    let zoom: MusicRoute?
    @ViewBuilder let end: End
    @Environment(\.dynamicTypeSize) private var typeSize

    var body: some View {
        let side = LibraryMetric.entityCover
        let corner = row.kind == .artist ? side / 2 : Theme.cornerSmall
        // Large text: the tag goes under the words instead of squeezing them.
        let under = typeSize.isAccessibilitySize
        let layout = under ? AnyLayout(VStackLayout(alignment: .leading, spacing: 0)) : AnyLayout(HStackLayout(spacing: 0))
        layout {
            EntityLine(title: row.title, line: row.line) {
                OutsideCover(url: row.imageUrl, side: side, corner: corner).musicZoomSource(zoom, row: "holen", corner: corner)
            }
            end.padding(.trailing, Theme.edgeSpacing)
                .padding(.leading, under ? Theme.edgeSpacing + side + SwiftlyTokens.Spacing.md : 0)
                .layoutPriority(1)
        }
        .accessibilityElement(children: .combine)
    }
}

/// The capsule at the end of a request's row: the dot and the core's own words.
struct RequestTag: View {
    let status: RequestStatus
    let word: String
    /// How far it is loaded; most servers cannot tell.
    var percent: UInt8?

    var body: some View {
        HStack(spacing: SwiftlyTokens.Spacing.xs) {
            Circle().fill(RequestMark.dot(status)).frame(width: SwiftlyTokens.Spacing.xs + 2, height: SwiftlyTokens.Spacing.xs + 2)
            Text(verbatim: word).partText(SwiftlyTokens.TypeScale.captionStrong).lineLimit(1).foregroundStyle(Theme.font)
            if let percent {
                Text((Double(percent) / 100).formatted(.percent.precision(.fractionLength(0))))
                    .partText(SwiftlyTokens.TypeScale.captionStrong).monospacedDigit().lineLimit(1).foregroundStyle(Theme.fontQuiet)
            }
        }
        .musicParts()
    }
}

extension View {
    /// The core's sentence when a request, a yes or a no did not go through, as the app's short note.
    func requestNotice() -> some View { modifier(RequestNotice()) }
}

private struct RequestNotice: ViewModifier {
    private let requests = AppCore.shared.session.requests

    func body(content: Content) -> some View {
        content
            .overlay(alignment: .top) {
                if let notice = requests.part.notice {
                    SwiftlyToast(text: notice, placement: .top, close: { requests.dismissNotice() })
                        .environment(\.swiftlyToastLook, MusicPartsA.toastLook)
                        .id(notice)
                }
            }
            .animation(Motion.noticeEase, value: requests.part.notice)
    }
}
