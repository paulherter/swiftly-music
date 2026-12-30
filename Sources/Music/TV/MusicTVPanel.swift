import SwiftUI
import SwiftlyDesign
import SwiftlyMusicCore

// What stands over a page on Apple TV: a menu beside its button, a panel or a question in the middle. All of them are one
// carrier, a cover with a clear ground: the remote cannot leave it, Menu closes it and nothing else, and the focus goes back to
// the button it came from.

// MARK: - The carrier

extension View {
    /// Hangs a cover on the view through which the page stays visible. `gone` runs once it has left the screen: whatever opens
    /// the next cover or page waits for that.
    func musicTVCover<Content: View>(opened: Binding<Bool>, gone: @escaping () -> Void = {},
                                     @ViewBuilder content: @escaping () -> Content) -> some View {
        fullScreenCover(isPresented: opened, onDismiss: gone) {
            content()
                .frame(maxWidth: .infinity, maxHeight: .infinity)
                .ignoresSafeArea()
                .presentationBackground(.clear)   // glass-ok: our own panel over the page
                // A presentation of its own: the root's handler does not reach it.
                .onPlayPauseCommand { AppCore.shared.nowPlaying.source?.togglePlay() }
                .musicMenuSheetLook()
        }
    }

    /// A menu beside its button. A chosen row closes it first and acts once it has gone.
    func musicTVMenu(opened: Binding<Bool>, rows: @escaping () -> [MusicTVMenuRow]) -> some View {
        modifier(MusicTVMenuCarrier(opened: opened, rows: rows))
    }
}

private struct MusicTVMenuCarrier: ViewModifier {
    @Binding var opened: Bool
    let rows: () -> [MusicTVMenuRow]
    @State private var next: (() -> Void)?

    func body(content: Content) -> some View {
        content.background {
            Color.clear.musicTVCover(opened: $opened, gone: act) {
                MusicTVPanel(place: .besideRecord, width: MusicTVSpec.menuWidth) {
                    MusicTVMenuList(rows: rows()) { _, row in
                        next = row.perform
                        opened = false
                    }
                }
            }
        }
    }

    private func act() {
        let run = next
        next = nil
        run?()
    }
}

/// The surface of a menu or a panel at its place. Flat: no shadow, no edge.
struct MusicTVPanel<Content: View>: View {
    enum Place {
        /// In the middle of the dimmed page.
        case middle
        /// Beside "Mehr" under a cover, over the glass group of the player, over the song at its left.
        case besideRecord, overBar, overSong
    }

    var place = Place.middle
    let width: CGFloat
    @ViewBuilder let content: Content
    @State private var stands = false

    private var middle: Bool { place == .middle }

    private var alignment: Alignment {
        switch place {
        case .middle: .center
        case .besideRecord, .overSong: .bottomLeading
        case .overBar: .bottomTrailing
        }
    }

    private var anchor: UnitPoint {
        switch place {
        case .middle: .center
        case .besideRecord, .overSong: .bottomLeading
        case .overBar: .bottomTrailing
        }
    }

    /// From the lower edge of the screen to the lower edge of the menu.
    private var bottom: CGFloat {
        switch place {
        case .middle: 0
        case .besideRecord: Theme.screenHeight - MusicTVSpec.menuRecordBottom
        case .overBar, .overSong: Theme.screenHeight - MusicTVSpec.menuPlayerBottom
        }
    }

    var body: some View {
        let shape = RoundedRectangle(cornerRadius: MusicTVSpec.panelCorner, style: .continuous)
        ZStack(alignment: alignment) {
            if middle { SwiftlyTokens.Colors.surfaceOverlay.color } else { SwiftlyTokens.Colors.baseBlack.color.opacity(MusicTVSpec.menuVeil) }
            content
                .frame(width: width)
                .clipShape(shape)
                .background { Color.clear.swiftlyGlass(.menue, in: shape) }
                // Only the size: a row that begins invisible cannot take the focus.
                .scaleEffect(stands || Theme.motionReduced ? 1 : MusicTVSpec.menuEnter, anchor: anchor)
                .padding(.leading, place == .besideRecord ? MusicTVSpec.menuRecordLeading : place == .overSong ? Theme.edgePage : 0)
                .padding(.trailing, place == .overBar ? Theme.edgePage : 0)
                .padding(.bottom, bottom)
        }
        .accessibilityElement(children: .contain)
        .accessibilityAddTraits(.isModal)
        .onAppear { withAnimation(SwiftlyMenuMotion.open) { stands = true } }
    }
}

// MARK: - Rows

/// The rows of a menu: glyph or check, words, value. The focus begins on `start`, else on the chosen row, else on the first.
struct MusicTVMenuList: View {
    /// The quiet word over the rows ("Abspielen auf").
    var title: Text?
    let rows: [MusicTVMenuRow]
    var start: Int?
    let choose: (Int, MusicTVMenuRow) -> Void
    @FocusState private var focus: Int?
    @State private var last: Int?

    private var first: Int {
        if let last, rows.indices.contains(last) { return last }
        if let start, rows.indices.contains(start) { return start }
        return rows.firstIndex(where: \.selected) ?? 0
    }

    var body: some View {
        let pad = MusicTVSpec.menuPad
        ScrollView(.vertical) {
            VStack(alignment: .leading, spacing: 0) {
                if let title {
                    title.font(MusicTVType.menuValue).foregroundStyle(Theme.fontQuiet).lineLimit(1)
                        .padding(.horizontal, MusicTVSpec.menuInset)
                        .frame(height: MusicTVSpec.menuTitle)
                        .accessibilityAddTraits(.isHeader)
                }
                ForEach(Array(rows.enumerated()), id: \.offset) { at, row in
                    Button { choose(at, row) } label: { MusicTVMenuLine(row: row) }
                        .buttonStyle(.tvRow(tall: true))
                        .disabled(!row.enabled)
                        .focused($focus, equals: at)
                        .accessibilityAddTraits(row.selected ? .isSelected : [])
                }
            }
            .padding(pad)
        }
        .scrollIndicators(.hidden)
        .scrollBounceBehavior(.basedOnSize)
        .frame(height: min(rows.reduce(title == nil ? 0 : MusicTVSpec.menuTitle) { $0 + $1.height }, MusicTVSpec.menuMax) + 2 * pad)
        .focusSection()
        .defaultFocus($focus, first, priority: .userInitiated)
        .task { await hold() }
        .onChange(of: focus) { _, now in if let now { last = now } }
        // A row went away under the focus (a device left, a song without an album): the nearest one takes it.
        .onChange(of: rows.count) { _, count in
            if let at = last, at >= count { last = max(count - 1, 0) }
            Task { @MainActor in await hold() }
        }
    }

    private func hold() async {
        await swiftlyTakeFocus(free: { focus == nil }) { focus = first }
    }
}

private struct MusicTVMenuLine: View {
    let row: MusicTVMenuRow
    @Environment(\.isFocused) private var focused

    var body: some View {
        HStack(spacing: SwiftlyTokens.TV.Spacing.md) {
            if let symbol = row.symbol { glyph(symbol).frame(width: MusicTVSpec.menuGlyphSlot, height: MusicTVSpec.menuGlyphSlot) }
            VStack(alignment: .leading, spacing: 0) {
                row.title.font(MusicTVType.menuTitle).foregroundStyle(ink)
                if let detail = row.detail { detail.font(MusicTVType.menuValue).foregroundStyle(focused ? ink : Theme.fontQuiet) }
            }
            // The words take the whole width; a spacer would keep a gap of its own at the right of a long row.
            .frame(maxWidth: .infinity, alignment: .leading)
            if row.busy {
                SwiftlySpinner(color: ink, diameter: MusicTVSpec.menuGlyph)
            } else {
                if let value = row.value { value.font(MusicTVType.menuValue).monospacedDigit().foregroundStyle(focused ? ink : Theme.fontQuiet) }
                if row.selected { glyph("checkmark") }
            }
        }
        .lineLimit(1)
        .padding(.horizontal, MusicTVSpec.menuInset)
        .frame(height: row.height)
        .contentShape(Rectangle())
        .accessibilityElement(children: .combine)
    }

    private func glyph(_ symbol: String) -> some View {
        Image(icon: symbol, size: MusicTVSpec.menuGlyph)
            .font(.app(size: MusicTVSpec.menuGlyph))
            .foregroundStyle(ink)
            .accessibilityHidden(true)
    }

    private var ink: Color {
        if focused { return Theme.reason }
        return row.cautionary ? Theme.warning : row.selected ? Theme.accent : Theme.font
    }
}

// MARK: - A question

/// **One question, two answers.** It begins on "Abbrechen"; Menu is the same answer.
struct MusicTVPanelQuestion: View {
    let title: String
    /// Only where it names the problem.
    var text: String?
    let confirm: String
    let cancel: () -> Void
    let run: () -> Void

    var body: some View {
        MusicTVPanel(width: MusicTVSpec.panelWidth) {
            VStack(alignment: .leading, spacing: SwiftlyTokens.TV.Spacing.md) {
                VStack(alignment: .leading, spacing: SwiftlyTokens.TV.Spacing.xs) {
                    Text(verbatim: title).font(MusicTVType.pickTitle).foregroundStyle(Theme.font).lineLimit(2)
                        .accessibilityAddTraits(.isHeader)
                    if let text { Text(verbatim: text).font(MusicTVType.meta).foregroundStyle(Theme.fontQuiet).lineLimit(3) }
                }
                .fixedSize(horizontal: false, vertical: true)
                MusicTVAnswers(confirm: Text(verbatim: confirm), confirmFirst: false, cancel: cancel, run: run)
                    .padding(.top, SwiftlyTokens.TV.Spacing.sm)
            }
            .padding(MusicTVSpec.panelInset)
        }
    }
}

/// The two buttons of a panel. The focus always begins on "Abbrechen", wherever it stands.
struct MusicTVAnswers: View {
    let confirm: Text
    /// The answer stands at the left and is the wide one.
    let confirmFirst: Bool
    let cancel: () -> Void
    let run: () -> Void
    @FocusState private var focus: Answer?

    private enum Answer { case cancel, confirm }

    var body: some View {
        HStack(spacing: SwiftlyTokens.TV.Spacing.sm) {
            if confirmFirst { yes }
            Button(action: cancel) { Text("Abbrechen") }
                .buttonStyle(.secondary(area: Theme.raised, size: .large))
                .focused($focus, equals: .cancel)
                .frame(width: confirmFirst ? MusicTVSpec.panelSafeButton : nil)
            if !confirmFirst { yes }
        }
        .focusSection()
        .defaultFocus($focus, .cancel, priority: .userInitiated)
        .task { await swiftlyTakeFocus(free: { focus == nil }) { focus = .cancel } }
    }

    private var yes: some View {
        Button(action: run) { confirm }
            .buttonStyle(.secondary(area: Theme.raised, size: .large))
            .focused($focus, equals: .confirm)
    }
}
