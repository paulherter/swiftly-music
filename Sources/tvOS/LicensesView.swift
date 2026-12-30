import SwiftUI
import SwiftlyDesign

// Settings > Open-source licenses (Apple TV).
// Left the components, right what belongs to the focused one: details, source and full text.
// The TV has no pointer and no browser, so every paragraph on the right is focusable and
// scrolling happens by moving focus, as the remote does anyway. Addresses are shown as text
// to type. The data comes from `LicenseState`, the same source as on the other platforms;
// the license wording stays English.

struct TVLicensesView: View {
    let close: () -> Void

    fileprivate enum Choice: Hashable {
        case offering
        case component(String)
    }
    /// Inside a text only its beginning has a name, the way in from the list: naming every paragraph would
    /// draw the page anew with each step of the remote. Deeper in the text the place is nil.
    fileprivate enum Place: Hashable {
        case left(Choice)
        case text
    }

    private let inventory = LicenseState.shared
    #if SWIFTLY_MUSIC
    /// Swiftly Music has no video player, so neither its libraries nor their written offer stand here.
    private static let first = Choice.component(LicenseState.shared?.music.first?.id ?? "")
    #else
    private static let first = Choice.offering
    #endif
    @State private var choice = Self.first
    @FocusState private var place: Place?

    var body: some View {
        ZStack(alignment: .topLeading) {
            Theme.reason.ignoresSafeArea()
            HStack(alignment: .top, spacing: SwiftlyTokens.TV.Spacing.xl + SwiftlyTokens.TV.Spacing.md) {
                left
                    .frame(width: 560, alignment: .topLeading)
                    .frame(maxHeight: .infinity, alignment: .topLeading)
                    .focusSection()
                LicenseText(choice: choice, place: $place)
                    .equatable()
                    .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
                    .focusSection()
            }
            .padding(.horizontal, Theme.edgePage)
            .padding(.vertical, Theme.edgeTop)
        }
        .ignoresSafeArea(edges: .horizontal)
        .defaultFocus($place, .left(Self.first))
        .onChange(of: place) { _, new in
            if case let .left(w) = new { choice = w }
        }
        // Back from the text goes to the list first; only a second Back leaves the page, as in the profile.
        .onExitCommand {
            if case .left = place { close() } else { place = .left(choice) }
        }
    }

    // MARK: Left

    private var left: some View {
        VStack(alignment: .leading, spacing: 0) {
            Text("Open-Source-Lizenzen")
                .font(Theme.titleLarge)
                .foregroundStyle(Theme.font)
                .padding(.leading, SwiftlyTokens.TV.Spacing.md)
            ScrollView {
                VStack(alignment: .leading, spacing: 0) {
                    #if SWIFTLY_MUSIC
                    if let inventory {
                        ForEach(inventory.music) { b in row(.component(b.id), b.name) }
                    } else {
                        row(Self.first, String(localized: "Open-Source-Lizenzen"))
                    }
                    #else
                    if let inventory {
                        GroupsTitle(text: "Wiedergabe")
                        ForEach(inventory.components(group: "player")) { b in row(.component(b.id), b.name) }
                        row(.offering, String(localized: "Quelltext und schriftliches Angebot"))
                        Text("Frühere Versionen enthielten VLCKit und libVLC (LGPL 2.1 oder später). Das schriftliche Angebot für ihren Quelltext gilt weiter, siehe „Quelltext und schriftliches Angebot“.")
                            .font(Theme.body)
                            .foregroundStyle(Theme.fontQuiet)
                            .padding(.leading, SwiftlyTokens.TV.Spacing.md)
                            .padding(.top, SwiftlyTokens.TV.Spacing.xs)
                        group("Weitere Bausteine", inventory.components(group: "app"))
                    } else {
                        row(.offering, String(localized: "Quelltext und schriftliches Angebot"))
                    }
                    #endif
                }
                .padding(.vertical, SwiftlyTokens.TV.Spacing.xs)
            }
            .scrollIndicators(.hidden)
            .scrollClipDisabled()
            // The list starts below the title and fades out in that strip, so a scrolled row never runs over it.
            .fadesUnderHeader(24)
        }
    }

    @ViewBuilder
    private func group(_ title: LocalizedStringKey, _ list: [LicenseComponent]) -> some View {
        if !list.isEmpty {
            GroupsTitle(text: title).padding(.top, SwiftlyTokens.TV.Spacing.lg)
            ForEach(list) { b in row(.component(b.id), b.name) }
        }
    }

    private func row(_ target: Choice, _ name: String) -> some View {
        SwiftlyRow(.action, name: name) { place = .text }
            .focused($place, equals: .left(target))
    }
}

// MARK: Right

/// The text of one component. It is a view of its own that only follows the choice: the longest list has more than
/// 1800 paragraphs, and reading and cutting it again for every step of the focus made each step take seconds.
/// The focus engine also compares every focusable piece with the others at each step, lazy stack or not, so a text
/// that long is shown in fewer pieces, each at most a screen high.
private struct LicenseText: View, Equatable {
    let choice: TVLicensesView.Choice
    let place: FocusState<TVLicensesView.Place?>.Binding

    private let inventory = LicenseState.shared

    init(choice: TVLicensesView.Choice, place: FocusState<TVLicensesView.Place?>.Binding) {
        self.choice = choice
        self.place = place
    }

    nonisolated static func == (a: Self, b: Self) -> Bool { a.choice == b.choice }

    var body: some View {
        Pages(blocks: blocks, place: place).id(choice)
    }

    /// The text grows as it is read. Laid out as a whole, the longest one held the page for almost two seconds the moment its
    /// row came into focus; a press on the remote in that time was heard as two and skipped a row.
    private struct Pages: View {
        let blocks: [Block]
        let place: FocusState<TVLicensesView.Place?>.Binding
        @State private var shown = Self.step
        private static let step = 40
        /// The next pieces come this many pieces before the end, so the focus always finds one below.
        private static let ahead = 15

        var body: some View {
            ScrollView {
                LazyVStack(alignment: .leading, spacing: SwiftlyTokens.TV.Spacing.xs) {
                    ForEach(Array(blocks.prefix(shown).enumerated()), id: \.offset) { spot, block in
                        Paragraph(block: block, entry: spot == 0 ? place : nil)
                            .onAppear { if spot >= shown - Self.ahead, shown < blocks.count { shown += Self.step } }
                    }
                }
                .padding(.vertical, SwiftlyTokens.TV.Spacing.xs)
            }
            .scrollIndicators(.hidden)
            .scrollClipDisabled()
        }
    }

    /// Short texts keep one piece per paragraph. Of a long one, neighbouring paragraphs share a piece up to
    /// `lines` lines, and a paragraph longer than that is cut between words: the focus would skip its end.
    private static func pieces(_ paragraphs: [String], from count: Int = 200, lines: Int = 14, letters: Int = 56) -> [String] {
        guard paragraphs.count > count else { return paragraphs }
        var result: [String] = [], piece = "", used = 0
        func complete() {
            if !piece.isEmpty { result.append(piece) }
            piece = ""
            used = 0
        }
        for paragraph in paragraphs {
            var rest = paragraph[...]
            while !rest.isEmpty {
                var part = rest.prefix(lines * letters)
                if part.endIndex < rest.endIndex, let gap = part.lastIndex(of: " "), gap > part.startIndex { part = part[..<gap] }
                rest = rest[part.endIndex...].drop { $0 == " " }
                let height = part.count / letters + 1
                if used > 0, used + 1 + height > lines { complete() }
                piece += (used > 0 ? "\n\n" : "") + part
                used += (used > 0 ? 1 : 0) + height
            }
        }
        complete()
        return result
    }

    private struct Block {
        let text: String
        var title = false
    }

    private struct Paragraph: View {
        let block: Block
        /// Set on the first paragraph only, the way in from the list.
        let entry: FocusState<TVLicensesView.Place?>.Binding?

        var body: some View {
            if let entry { button.focused(entry, equals: .text) } else { button }
        }

        private var button: some View {
            Button {} label: {
                Text(verbatim: block.text)
                    .font(block.title ? Theme.rail : Theme.body)
                    .lineSpacing(5)
                    .multilineTextAlignment(.leading)
            }
            .buttonStyle(LicenseBlockStyle(title: block.title))
        }
    }

    private var blocks: [Block] {
        guard let inventory else {
            return [Block(text: String(localized: "Die Lizenzliste fehlt in dieser Fassung. Du findest sie auf GitHub in THIRD-PARTY-NOTICES.md."))]
        }
        switch choice {
        case .offering:
            var result: [Block] = [Block(text: inventory.offering.title, title: true)]
            for segment in inventory.offering.sections {
                result.append(Block(text: segment.title, title: true))
                result += segment.paragraphs.map { Block(text: $0) }
            }
            return result
        case let .component(id):
            guard let b = inventory.component(id: id) else { return [] }
            var result: [Block] = [
                Block(text: b.name, title: true),
                Block(text: "\(String(localized: "Fassung")): \(b.version)\n\(String(localized: "Lizenz")): \(b.license)\n\(String(localized: "Urheber")): \(b.author)\n\(String(localized: "Quelle")): \(b.source)"),
            ]
            if let note = b.note { result.append(Block(text: note)) }
            for file in b.texts {
                guard let text = LicenseState.text(file) else {
                    result.append(Block(text: String(localized: "Der Text fehlt in dieser Fassung.")))
                    continue
                }
                result.append(Block(text: String(localized: "Lizenztext"), title: true))
                result += Self.pieces(LicenseState.paragraphs(from: text)).map { Block(text: $0) }
            }
            return result
        }
    }
}

/// A paragraph of the full text: flat at rest, the calm fill of every row in the app when focused.
private struct LicenseBlockStyle: ButtonStyle {  // lint-components: allow tv focus style, package tv mode pending
    let title: Bool

    func makeBody(configuration: Configuration) -> some View {
        ContentBody(configuration: configuration, title: title)
    }

    private struct ContentBody: View {
        let configuration: ButtonStyleConfiguration
        let title: Bool
        @Environment(\.isFocused) private var focus

        var body: some View {
            configuration.label
                .foregroundStyle(title || focus ? Theme.font : Theme.fontQuiet)
                .padding(.horizontal, SwiftlyTokens.TV.Spacing.md) // token-lint: allow licence page spacing as before, tokenised in the design wave
                .padding(.vertical, SwiftlyTokens.TV.Spacing.sm) // token-lint: allow licence page spacing as before, tokenised in the design wave
                .frame(maxWidth: .infinity, alignment: .leading)
                .background(focus ? Theme.focusArea : Color.clear,
                            in: RoundedRectangle(cornerRadius: Theme.corner, style: .continuous))
                .animation(Theme.focusAnimation, value: focus)
        }
    }
}
