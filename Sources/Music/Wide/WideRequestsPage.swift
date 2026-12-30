import SwiftlyDesign
import SwiftlyMusicCore
import SwiftUI

/// **"Anfragen" on iPad and Mac**: the account's own requests with where each stands. Who may decide has a second list behind a
/// chip, the ones that wait for a yes. The phone has a page for each.
struct WideRequestsPage: View {
    let bottomClearance: CGFloat
    /// The list that waits for a decision is chosen.
    @State private var decides: Bool

    @Environment(\.sectionActive) private var sectionActive
    private let requests = AppCore.shared.session.requests

    init(decides: Bool, bottomClearance: CGFloat) {
        self.bottomClearance = bottomClearance
        _decides = State(initialValue: decides)
    }

    private var manages: Bool {
        if case .on(let manage, _, _, _) = requests.part.availability { manage } else { false }
    }

    var body: some View {
        let part = requests.part
        let lists = part.lists
        let deciding = decides && manages
        Group {
            if manages {
                WideListPage(title: String(localized: "Anfragen (Bereich)"), tintKeys: WideStartPage.glow, bottomClearance: bottomClearance, refresh: { requests.refresh() }) {
                    SwiftlyChip(String(localized: "Meine"), selected: !deciding) { choose(false) }
                    SwiftlyChip(Self.word(part), selected: deciding) { choose(true) }
                } content: { _ in list(lists, deciding: deciding) }
            } else {
                WideListPage(title: String(localized: "Anfragen (Bereich)"), tintKeys: WideStartPage.glow, bottomClearance: bottomClearance, refresh: { requests.refresh() }) { _ in
                    list(lists, deciding: false)
                }
            }
        }
        .followsRequests(sectionActive)
    }

    private func choose(_ waiting: Bool) {
        guard decides != waiting else { return }
        SwiftlyHaptics.select()
        withAnimation(Theme.reveal) { decides = waiting }
    }

    /// "Freigeben 3"
    private static func word(_ part: RequestsPart) -> String {
        guard case .loaded(_, let waiting) = part.lists, !waiting.isEmpty else { return part.approveLabel }
        return part.approveLabel + " " + waiting.count.formatted()
    }

    private func list(_ lists: RequestLists, deciding: Bool) -> some View {
        WideWait(waits: lists == .loading) {
            switch lists {
            case .loading: EmptyView()   // `WideWait` shows the shapes
            case .error(let message, let retry):
                WideFailed(title: String(localized: "Server ist abgetaucht"), line: message, retry: retry) { requests.refresh() }
            case .loaded(let mine, let waiting):
                let rows = deciding ? waiting : mine
                if rows.isEmpty {
                    if deciding { WideStatus(symbol: "checkmark", title: String(localized: "Alles erledigt")) } else {
                        WideStatus(symbol: "magnifyingglass", title: String(localized: "Hier ist noch nichts"))
                    }
                } else {
                    LazyVStack(spacing: 0) {
                        // The core names nobody yet, so no row says who asked.
                        ForEach(rows, id: \.id) { row in WideRequestRow(row: row, decides: deciding, person: row.person) }
                    }
                    .padding(.horizontal, WideMetric.pageMargin)
                    .animation(Motion.noticeMove, value: rows.map(\.id))
                }
            }
        } shapes: { WideRequestShapes().padding(.horizontal, WideMetric.pageMargin) }
    }
}

private enum WideRequestMetric {
    static let row: CGFloat = 76       // token-lint: allow template: a request
    static let cover: CGFloat = 60     // token-lint: allow template: a request
    static let corner: CGFloat = 10    // token-lint: allow template: a request
    static let gap: CGFloat = 16       // token-lint: allow template: words at 76
    static let dot: CGFloat = 7        // token-lint: allow template: a request
    static let glyph: CGFloat = 16     // token-lint: allow glyph of a chip, as Bibliothek's
}

/// One request: picture and words, from the middle on where it stands, and at the right what can be done.
private struct WideRequestRow: View {
    let row: RequestRow
    let decides: Bool
    /// Who asked, where it is known.
    let person: String?
    @Environment(\.musicPush) private var push
    private let requests = AppCore.shared.session.requests

    var body: some View {
        HStack(spacing: SwiftlyTokens.Spacing.md) {
            face
            if decides { answers } else { state }
        }
        .frame(minHeight: WideRequestMetric.row)
        .overlay(alignment: .bottom) {
            Theme.line.frame(height: 1).padding(.leading, WideRequestMetric.cover + WideRequestMetric.gap)   // token-lint: allow hairline
        }
        .disabled(row.busy)
        .opacity(row.busy ? 0.5 : 1)   // token-lint: allow while the answer goes out
        .accessibilityElement(children: .contain)
    }

    @ViewBuilder private var face: some View {
        if let page = HolenRoute.route(for: row.key) {
            Button { push(page) } label: { words(page) }.buttonStyle(Theme.PressButton(.wide)).musicPointer()
        } else { words(nil) }
    }

    private func words(_ page: MusicRoute?) -> some View {
        let person = person.map { String(localized: "von \($0)") }
        let line = [row.line, row.kindWord, decides ? person : nil].compactMap { $0 }.joined(separator: " · ")
        let corner = row.kind == .artist ? WideRequestMetric.cover / 2 : WideRequestMetric.corner
        return HStack(spacing: WideRequestMetric.gap) {
            OutsideCover(url: row.imageUrl, side: WideRequestMetric.cover, corner: corner, person: row.kind == .artist)
                .musicZoomSource(page, row: "holen", corner: corner)
            VStack(alignment: .leading, spacing: 2) {   // token-lint: allow title to line, as the media row
                Text(verbatim: row.title).growing(Theme.listTitleStep).foregroundStyle(Theme.font)
                if !line.isEmpty { Text(verbatim: line).growing(Theme.captionDefaultStep).foregroundStyle(Theme.fontQuiet) }
            }
            .lineLimit(1)
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .contentShape(Rectangle())
    }

    /// Dot and words in the second half of the row.
    private var state: some View {
        HStack(spacing: SwiftlyTokens.Spacing.sm) {
            Circle().fill(RequestMark.dot(row.status)).frame(width: WideRequestMetric.dot, height: WideRequestMetric.dot)
            Text(verbatim: said).growing(Theme.captionDefaultStep).foregroundStyle(Theme.fontQuiet).lineLimit(1)
            Spacer(minLength: 0)
            if row.canWithdraw {
                SwiftlyChip(requests.part.withdrawLabel) { SwiftlyHaptics.tap(.light); requests.withdraw(id: row.id) }.fixedSize()
            } else if row.canRetry {
                SwiftlyChip(String(localized: "Nochmal anfragen")) { SwiftlyHaptics.tap(.light); requests.request(row.key) }.fixedSize()
            }
        }
        .musicParts()
        .frame(maxWidth: .infinity, alignment: .leading)
    }

    /// A no or a failure also says why, where the server gives a reason.
    private var said: String {
        switch row.status {
        case .declined, .failed: [row.label, row.detail].compactMap { $0 }.joined(separator: " · ")
        default: row.label
        }
    }

    @ViewBuilder private var answers: some View {
        if row.canDecide {
            HStack(spacing: SwiftlyTokens.Spacing.sm) {
                SwiftlyChip(requests.part.approveLabel, icon: Image(icon: "checkmark", size: WideRequestMetric.glyph)) {
                    SwiftlyHaptics.tap(.light)
                    requests.approve(id: row.id)
                }
                .accessibilityLabel(Text(verbatim: requests.part.approveLabel + ", " + row.title))
                SwiftlyChip(requests.part.declineLabel, icon: Image(icon: "xmark", size: WideRequestMetric.glyph), action: decline)
                    .accessibilityLabel(Text(verbatim: requests.part.declineLabel + ", " + row.title))
            }
            .musicParts()
            .fixedSize()
        }
    }

    /// A no cannot be taken back: the window asks, and takes the reason if there is one.
    private func decline() {
        let requests = requests, id = row.id
        WideNameState.shared.ask(title: String(localized: "„\(row.title)“ ablehnen?"), button: requests.part.declineLabel,
                                 hint: String(localized: "Grund"), optional: true) { reason in
            requests.decline(id: id, reason: reason.isEmpty ? nil : reason)
        }
    }
}

private struct WideRequestShapes: View {
    var body: some View {
        VStack(spacing: 0) {
            ForEach(0 ..< 8, id: \.self) { _ in   // token-lint: allow a screen of requests
                HStack(spacing: WideRequestMetric.gap) {
                    SwiftlySkeleton(corner: WideRequestMetric.corner, fill: Theme.area)
                        .frame(width: WideRequestMetric.cover, height: WideRequestMetric.cover)
                    VStack(alignment: .leading, spacing: SwiftlyTokens.Spacing.sm) {
                        SwiftlySkeletonBar(width: 160, height: 14, fill: Theme.area)   // token-lint: allow placeholder title
                        SwiftlySkeletonBar(width: 100, height: 11, fill: Theme.area)   // token-lint: allow placeholder line
                    }
                    Spacer(minLength: 0)
                }
                .frame(height: WideRequestMetric.row)
            }
        }
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(Text("Lädt"))
    }
}
