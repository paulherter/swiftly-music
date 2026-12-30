import SwiftUI
import SwiftlyDesign
import SwiftlyMusicCore

/// **"Anfragen" on Apple TV**: what the account asked for, in the core's order. A press does what stands at the end of the row;
/// where nothing stands there it opens the page of the thing. Deciding about the requests of others is not for the couch.
struct MusicTVRequests: View {
    let playing: PlayerNowPlaying
    let door: MusicTVDoor
    @FocusState private var focus: Place?
    @State private var last: Place?
    /// The request the question on the screen is about.
    @State private var asked: RequestRow?
    @State private var asks = false
    @Environment(\.musicPush) private var push
    private let requests = AppCore.shared.session.requests

    private enum Place: Hashable {
        /// Nothing to choose, yet something has to hold the focus, or Menu could not close the page.
        case hold
        case row(String)
    }

    private var rows: [RequestRow]? { if case .loaded(let mine, _) = requests.part.lists { mine } else { nil } }
    private var failed: Bool { if case .error = requests.part.lists { true } else { false } }

    var body: some View {
        let rows = rows
        ZStack(alignment: .topLeading) {
            MusicTVPageGround(look: .glow(MusicTVTone.start))
            switch requests.part.lists {
            case .error(let words, let retry):
                MusicTVStatus(mode: .error, symbol: "wifi.exclamationmark", title: String(localized: "Server ist abgetaucht"), text: words, button: retry) { requests.refresh() }
            case .loaded(let mine, _) where !mine.isEmpty:
                list(mine).transition(.opacity)
            case .loaded:
                MusicTVStatus(mode: .empty, symbol: "magnifyingglass", title: String(localized: "Hier ist noch nichts"), takesFocus: false)
                    .focusable()
                    .focused($focus, equals: .hold)
            case .loading:
                placeholder.focusable().focused($focus, equals: .hold).transition(.opacity)
            }
            Text("Anfragen (Bereich)")
                .font(MusicTVType.pageTitle)
                .foregroundStyle(Theme.font)
                .lineLimit(1)
                .accessibilityAddTraits(.isHeader)
                .padding(.leading, MusicTVSpec.requestLeading)
                .padding(.top, MusicTVSpec.requestTitleTop)
            MusicTVCornerPill(playing: playing, door: door)
        }
        .musicTVPage()
        .animation(Theme.motion(SwiftlyMotion.standard), value: rows?.map(\.id))
        .defaultFocus($focus, start(rows), priority: .userInitiated)
        .onChange(of: focus) { _, now in if let now { last = now } }
        .tvFocusGuard("requests", key: rows == nil)
        .musicTVRefocus(failed: failed, free: { focus == nil }) { focus = start(self.rows) }
        .followsRequests(true)
        .onChange(of: rows?.map(\.id)) { old, new in settle(old ?? [], new) }
        .background {
            Color.clear.musicTVCover(opened: $asks) {
                MusicTVPanelQuestion(title: String(localized: "„\(asked?.title ?? "")“ zurückziehen?"), confirm: requests.part.withdrawLabel, cancel: { asks = false }) {
                    asks = false
                    if let asked { requests.withdraw(id: asked.id) }
                }
            }
        }
    }

    // MARK: Focus

    private func start(_ rows: [RequestRow]?) -> Place {
        guard let rows, let first = rows.first else { return .hold }
        if case .row(let id) = last, rows.contains(where: { $0.id == id }) { return .row(id) }
        return .row(first.id)
    }

    /// A row that goes hands the focus to the one that takes its place, the last one to the page.
    private func settle(_ old: [String], _ new: [String]?) {
        if let new, case .row(let id) = last, !new.contains(id) {
            let at = min(old.firstIndex(of: id) ?? 0, new.count - 1)
            last = new.isEmpty ? .hold : .row(new[at])
        }
        Task { @MainActor in
            await swiftlyTakeFocus(free: { !asks && !failed && (focus == nil || (focus == .hold && rows?.isEmpty == false)) }) { focus = start(rows) }
        }
    }

    // MARK: Rows

    private func list(_ rows: [RequestRow]) -> some View {
        ScrollView(.vertical) {
            LazyVStack(spacing: MusicTVSpec.requestGap) {
                ForEach(rows, id: \.id) { row in
                    Button { press(row) } label: { MusicTVRequestLine(row: row, action: Self.action(row)) }
                        .buttonStyle(.tvRow(tall: true))
                        .focused($focus, equals: .row(row.id))
                }
            }
            .padding(.top, SwiftlyTokens.TV.Spacing.tileGap)
            .padding(.bottom, SwiftlyTokens.TV.Spacing.headerTop)
        }
        .scrollIndicators(.hidden)
        .mask { MusicTVTopFade(height: SwiftlyTokens.TV.Spacing.tileGap) }
        // The scroll view itself has the rows' width: content wider than its safe area was centred, 40 too far left.
        .frame(width: MusicTVSpec.requestWidth)
        .focusSection()
        .padding(.leading, MusicTVSpec.requestLeading)
        .padding(.top, MusicTVSpec.requestTop - SwiftlyTokens.TV.Spacing.tileGap)
    }

    private static func action(_ row: RequestRow) -> String? {
        if row.canWithdraw { return AppCore.shared.session.requests.part.withdrawLabel }
        return row.canRetry ? String(localized: "Nochmal anfragen") : nil
    }

    private func press(_ row: RequestRow) {
        guard !row.busy else { return }
        if row.canWithdraw {
            asked = row
            asks = true
        } else if row.canRetry {
            requests.request(row.key)
        } else if let page = HolenRoute.route(for: row.key) {
            push(page)
        }
    }

    private var placeholder: some View {
        MusicTVLate {
            VStack(spacing: MusicTVSpec.requestGap) {
                ForEach(0 ..< 5, id: \.self) { _ in
                    SwiftlySkeleton(corner: MusicTVSpec.requestCorner).frame(width: MusicTVSpec.requestWidth, height: MusicTVSpec.requestRow)
                }
            }
        }
        .padding(.leading, MusicTVSpec.requestLeading)
        .padding(.top, MusicTVSpec.requestTop)
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(Text("Lädt"))
    }
}

/// One request: cover, name, where it stands from the same place in every row, and what a press does.
private struct MusicTVRequestLine: View {
    let row: RequestRow
    let action: String?
    @Environment(\.isFocused) private var focused

    var body: some View {
        let ink = focused ? Theme.reason : Theme.font
        let round = row.kind == .artist
        let line = [row.line, row.kindWord].compactMap { $0 }.filter { !$0.isEmpty }.joined(separator: " · ")
        ZStack(alignment: .leading) {
            HStack(spacing: MusicTVSpec.requestWords) {
                MusicTVArt(entry: MusicTVEntry(row).lent(), side: MusicTVSpec.requestCover)
                    .clipShape(RoundedRectangle(cornerRadius: round ? MusicTVSpec.requestCover / 2 : MusicTVSpec.requestCoverCorner, style: .continuous))
                VStack(alignment: .leading, spacing: 0) {
                    Text(verbatim: row.title).font(MusicTVType.requestTitle)
                    Text(verbatim: line).font(MusicTVType.meta).opacity(MusicTVSpec.onGroundQuiet)
                }
            }
            .padding(.leading, MusicTVSpec.requestInset)
            .frame(width: MusicTVSpec.requestState - MusicTVSpec.requestWords, alignment: .leading)
            HStack(spacing: MusicTVSpec.requestDotGap) {
                Circle().fill(focused && row.status == .available ? ink : RequestMark.dot(row.status))
                    .frame(width: MusicTVSpec.requestDot, height: MusicTVSpec.requestDot)
                Text(verbatim: row.label).font(MusicTVType.meta)
                Spacer(minLength: 0)
                if row.busy {
                    SwiftlySpinner(color: ink, diameter: MusicTVSpec.menuGlyph)
                } else if let action {
                    Text(verbatim: action).font(MusicTVType.requestAction)
                }
            }
            .padding(.leading, MusicTVSpec.requestState)
            .padding(.trailing, MusicTVSpec.requestTrailing)
        }
        .lineLimit(1)
        .foregroundStyle(ink)
        .frame(width: MusicTVSpec.requestWidth, height: MusicTVSpec.requestRow)
        // In focus the white surface is the row style's.
        .background {
            if !focused { RoundedRectangle(cornerRadius: MusicTVSpec.requestCorner, style: .continuous).fill(Theme.area) }
        }
        .contentShape(Rectangle())
        .accessibilityElement(children: .combine)
    }
}

// MARK: - It has arrived

/// **"Falter ist da"**: for six seconds at the bottom right, one after the other. It takes no focus and never stands over the
/// big player; what arrives meanwhile waits for it to close.
struct MusicTVArrival: View {
    /// The pages are in front, not the player.
    let front: Bool
    private let requests = AppCore.shared.session.requests

    var body: some View {
        let arrival = front && requests.isOn ? requests.part.arrivals.first : nil
        ZStack {
            if let arrival {
                card(arrival)
                    .id(arrival.key)
                    .transition(.opacity)
                    .task(id: arrival.key) {
                        guard (try? await Task.sleep(for: MusicTVSpec.arrivalStays)) != nil else { return }
                        requests.dismissArrival(arrival.key)
                    }
            }
        }
        .padding(.trailing, Theme.edgePage)
        .padding(.bottom, MusicTVSpec.arrivalBottom)
        .ignoresSafeArea()
        .animation(Theme.motion(SwiftlyMotion.standard), value: arrival?.key)
        .allowsHitTesting(false)
    }

    private func card(_ arrival: RequestArrival) -> some View {
        let round = arrival.kind == .artist
        return HStack(spacing: MusicTVSpec.arrivalWords) {
            MusicTVArt(entry: MusicTVEntry(arrival, imageUrl: arrival.imageUrl ?? requests.imageUrl(of: arrival.key)).lent(), side: MusicTVSpec.arrivalCover)
                .clipShape(RoundedRectangle(cornerRadius: round ? MusicTVSpec.arrivalCover / 2 : MusicTVSpec.requestCoverCorner, style: .continuous))
            VStack(alignment: .leading, spacing: 0) {
                Text("\(arrival.title) ist da").font(MusicTVType.arrivalTitle).foregroundStyle(Theme.font)
                Text("Deine Anfrage").font(MusicTVType.time).foregroundStyle(Theme.fontQuiet)
            }
            .lineLimit(1)
            Spacer(minLength: 0)
        }
        .padding(.horizontal, MusicTVSpec.arrivalInset)
        .frame(width: MusicTVSpec.arrivalWidth, height: MusicTVSpec.arrivalHeight)
        .background(Theme.area, in: RoundedRectangle(cornerRadius: MusicTVSpec.arrivalCorner, style: .continuous))
        .accessibilityElement(children: .combine)
    }
}
