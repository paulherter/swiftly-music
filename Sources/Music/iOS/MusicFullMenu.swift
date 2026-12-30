import SwiftUI
import SwiftlyDesign

// **The choices and questions of Swiftly Music, as the Player's sheet from below** (`swiftlySheet`, `SwiftlyRow`). Nothing here
// draws glass or rows of its own. ONE host at the top of the tree (`MusicFullMenuHost`, in the root, the settings sheet and
// the open player), ONE state that says which menu stands (`MusicMenuState`), and the driver the pages call
// (`MusicFullMenu`), so a page's `@State` flag opens and closes it.

/// What one menu shows. The rows are values the page read in its own body pass (`refresh` keeps them fresh).
struct MusicMenuRequest {
    let id: String
    let title: Text?
    let rows: [SwiftlyMenuRowSpec]
    let act: (String) -> Void
    /// Called when the menu closed by its own row, a pull or the host: the driver's flag follows.
    var onClose: () -> Void = {}
}

/// Which menu stands. ONE enum: closed, open with a request, or closing (the request stays mounted while the card slides
/// out). Opening another menu while one stands swaps the rows, it never closes and reopens.
@MainActor
@Observable
final class MusicMenuState {
    static let shared = MusicMenuState()

    enum Phase {
        case closed
        case open(MusicMenuRequest)
        case closing(MusicMenuRequest)
    }

    private(set) var phase: Phase = .closed
    @ObservationIgnored private var closing: Task<Void, Never>?
    /// The drivers re-register their content on every body pass while open, so the host always reads the freshest closure.
    @ObservationIgnored private var latest: [String: MusicMenuRequest] = [:]

    var request: MusicMenuRequest? {
        switch phase {
        case .closed: nil
        case let .open(r), let .closing(r): latest[r.id] ?? r
        }
    }

    var isOpen: Bool { if case .open = phase { true } else { false } }

    /// The id of the menu that stands or fades.
    var currentID: String? { request?.id }

    func open(_ request: MusicMenuRequest) {
        closing?.cancel(); closing = nil
        latest[request.id] = request
        switch phase {
        case let .open(r) where r.id == request.id:
            phase = .open(request)
        case let .open(r):
            // Another menu takes over; the old driver's flag drops.
            latest[r.id] = nil
            phase = .open(request)
            r.onClose()
        case .closing, .closed:
            phase = .open(request)
        }
    }

    /// Keeps the standing menu's content fresh without touching the phase (no observation, no redraw of its own).
    func refresh(_ request: MusicMenuRequest) {
        guard currentID == request.id else { return }
        latest[request.id] = request
    }

    /// Closes the menu `id` if it is the one that stands; the card slides out, then the request leaves.
    func close(_ id: String? = nil) {
        guard case let .open(r) = phase, id == nil || r.id == id else { return }
        phase = .closing(r)
        r.onClose()
        closing = Task { @MainActor [weak self] in
            try? await Task.sleep(for: .milliseconds(300))
            guard !Task.isCancelled, let self, case let .closing(c) = self.phase, c.id == r.id else { return }
            self.latest[c.id] = nil
            self.phase = .closed
        }
    }
}

/// **The host: the one card of the app's menus.** Attached once above everything in the root; the settings sheet and the open
/// player bring their own.
struct MusicFullMenuHost: View {
    private var state: MusicMenuState { MusicMenuState.shared }

    var body: some View {
        Color.clear
            .allowsHitTesting(false)
            .swiftlySheet(opened: Binding(get: { state.isOpen }, set: { if !$0 { state.close() } })) {
                if let request = state.request { MusicMenuContent(request: request) { state.close() } }
            }
            .ignoresSafeArea()
    }
}

/// Title, rows, "Abbrechen". A pick closes the menu, then runs.
private struct MusicMenuContent: View {
    let request: MusicMenuRequest
    let close: () -> Void

    var body: some View {
        VStack(spacing: 0) {
            if let title = request.title { SwiftlySheetTitle(text: title, lines: 2) }
            ForEach(Array(request.rows.enumerated()), id: \.offset) { at, row in
                if at > 0, !isHint(request.rows[at - 1]) { SwiftlySheetLine() }
                line(row)
            }
            SwiftlySheetEnd(perform: close)
        }
        .accessibilityElement(children: .contain)
        .accessibilityIdentifier("PlayerFullMenu")
    }

    private func isHint(_ row: SwiftlyMenuRowSpec) -> Bool { if case .hint = row { true } else { false } }

    @ViewBuilder
    private func line(_ row: SwiftlyMenuRowSpec) -> some View {
        switch row {
        case let .check(id, label, _, selected, _, _):
            SwiftlyRow(.listEntry, title: Text(verbatim: label), selected: selected, look: .musicSheet(entry: true, chosen: selected),
                       action: {
                           // The one tick of every choice list; the pages behind it add none.
                           if !selected { SwiftlyHaptics.select() }
                           pick(id)
                       })
        case let .action(id, label, symbol, destructive):
            SwiftlyRow(destructive ? .destructive : .action, icon: symbol.map { Image(icon: $0, size: SwiftlyPartsTheme.rowIconSize) },
                       title: Text(verbatim: label), look: .musicSheet(), action: { pick(id) })
        case let .hint(text):
            Text(verbatim: text)
                .growing(Theme.captionDefaultStep)
                .foregroundStyle(Theme.fontQuiet)
                .frame(maxWidth: .infinity, alignment: .leading)
                .padding(.horizontal, Theme.edgeSpacing)
                .padding(.bottom, SwiftlyTokens.Spacing.md)
        default:
            EmptyView()   // the drivers below build no other rows
        }
    }

    private func pick(_ id: String) {
        close()
        request.act(id)
    }
}

// MARK: - Driver

/// **A choice or a list of answers.** Invisible itself: it opens and closes the host's card by the page's own flag.
struct MusicFullMenu: View {
    @Binding private var opened: Bool
    private let id: String
    private let title: () -> Text?
    /// The rows and the pick over the SAME list, read together in `body` (the page's state is current there; the host's
    /// body is not the place to read a page's `@State`: the root's sort menu came up with no title and no rows).
    private let resolve: () -> (rows: [SwiftlyMenuRowSpec], act: (String) -> Void)

    /// "Which one?": the entries with the chosen one checked; a pick runs `select` and closes.
    init<Record: Identifiable>(opened: Binding<Bool>, id: String = #fileID + "#" + "\(#line)", title: @escaping @autoclosure () -> LocalizedStringKey,
                               entries: @escaping @autoclosure () -> [Record], label: @escaping (Record) -> String,
                               isSelected: @escaping (Record) -> Bool, select: @escaping (Record) -> Void) {
        _opened = opened
        self.id = id
        self.title = { Text(title()) }
        self.resolve = {
            let list = entries()
            let rows = list.enumerated().map { SwiftlyMenuRowSpec.check(id: "\($0.offset)", label: label($0.element), selected: isSelected($0.element)) }
            return (rows, { picked in if let at = Int(picked), list.indices.contains(at) { select(list[at]) } })
        }
    }

    /// "What now?": a quiet note, then one row per answer (a cautionary one in the warning colour); an answer closes first, then runs.
    init(opened: Binding<Bool>, id: String = #fileID + "#" + "\(#line)", title: @escaping @autoclosure () -> String,
         answers: @escaping @autoclosure () -> [MusicMenuAnswer], note: String? = nil) {
        _opened = opened
        self.id = id
        self.title = { Text(verbatim: title()) }
        self.resolve = {
            let list = answers()
            var rows: [SwiftlyMenuRowSpec] = []
            if let note { rows.append(.hint(note)) }
            rows += list.enumerated().map { .action(id: "\($0.offset)", label: $0.element.title, symbol: $0.element.symbol, destructive: $0.element.cautionary) }
            return (rows, { picked in if let at = Int(picked), list.indices.contains(at) { list[at].perform() } })
        }
    }

    var body: some View {
        // Read here, in the page's own body pass: the values go to the host, never a closure over the page's state.
        let (rows, act) = resolve()
        let request = MusicMenuRequest(id: id, title: title(), rows: rows, act: act, onClose: { opened = false })
        let state = MusicMenuState.shared
        // A body pass while open: the host reads the newest rows.
        let _ = { if opened { state.refresh(request) } }()
        Color.clear
            .allowsHitTesting(false)
            .onChange(of: opened, initial: true) { _, now in
                if now { state.open(request) } else { state.close(id) }
            }
            .onDisappear { if opened { state.close(id) } }
    }
}

/// One answer of a "What now?" menu: a glyph, the words, whether it cannot be taken back, what it does.
struct MusicMenuAnswer {
    let symbol: String
    let title: String
    var cautionary = false
    let perform: () -> Void
}
