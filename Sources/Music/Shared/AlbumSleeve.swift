import SwiftUI
import SwiftlyDesign

/// What is set beside or under a sleeve. No title: the page still loads and quiet bars stand in the lines' places.
struct SleeveText {
    /// A name in `line` that opens something of its own.
    struct Name {
        let name: String
        let open: () -> Void
    }

    var title: String?
    /// A small line over the name: what kind of mix it is.
    var over: String?
    /// The artists.
    var line: String?
    /// The names inside `line` that can be tapped, in their order there.
    var names: [Name] = []
    /// A tap on the whole line, where the names do not stand side by side in one line.
    var openLine: (() -> Void)?
    var facts = ""
    var titleID = "page-title"
    /// Which lines will stand beside the name, for the bars while the page loads.
    var bars = Bars.line

    enum Bars { case over, line, plain }
}

/// Where the line under the name stands in the window, for a menu that opens at it (iPad). Not observed: it moves with every scroll.
@MainActor
final class SleeveLinePlace {
    var frame = CGRect.zero
}

extension EnvironmentValues {
    /// Set by a page whose line of artists opens a menu at itself.
    @Entry var sleeveLinePlace: SleeveLinePlace?
    /// How the quiet bars stand while a sleeve loads.
    @Entry var sleeveShapes = SleeveShapes()
}

/// The quiet bars of a loading sleeve: for the first moment they can stay away without giving up their
/// room.
struct SleeveShapes: Equatable, Sendable {
    /// Shares of the lines' width instead of the phone's fixed widths.
    var shares = false
    var hidden = false
    /// The cover is known although the words are not.
    var picture = true
}

/// The measures of a sleeve. They all come from the page: the part reads no screen, no window and no device.
struct SleeveMeasure {
    /// The square cover's side.
    var cover: CGFloat
    /// The width of the lines; `nil`: as wide as the cover.
    var text: CGFloat?
    /// Cover and lines in the middle (iPhone) or on one left edge (beside the songs).
    var alignment: HorizontalAlignment = .leading
    var titleLines = 2
    var lineLines = 1
    var factLines = 2
    /// An artist's picture is round.
    var round = false
    /// The bar at the top takes the title over once it has scrolled away (`SleeveTitleFoot`). Off where the sleeve stays put.
    var collapses = true
    /// A soft shadow under the picture (the phone's page).
    var lifted = true
}

/// **The sleeve: a cover with its name, its artists and its facts under it**. One part for the head of an album on
/// every device, and on the phone of every page with a head: a playlist, Lieblingssongs, a mix, an artist (round).
/// `below` is the place for a page's own buttons under the lines, in their width.
struct AlbumSleeve<Cover: View, Below: View>: View {
    let text: SleeveText
    let measure: SleeveMeasure
    /// The picture for the given side; corner, edge and shadow are the sleeve's.
    @ViewBuilder let cover: (CGFloat) -> Cover
    @ViewBuilder let below: () -> Below
    @Environment(\.sleeveShapes) private var shapes

    var body: some View {
        VStack(alignment: measure.alignment, spacing: SleeveMetric.coverGap) {
            picture
            VStack(alignment: measure.alignment, spacing: SleeveMetric.buttonGap) {
                VStack(alignment: measure.alignment, spacing: 0) {
                    if let title = text.title { lines(title) } else { SleeveBars(alignment: measure.alignment, whole: measure.text ?? measure.cover, line: text.bars == .line, over: text.bars == .over) }
                }
                .multilineTextAlignment(centred ? .center : .leading)
                if Below.self != EmptyView.self { below() }
            }
            .frame(width: measure.text ?? measure.cover, alignment: Alignment(horizontal: measure.alignment, vertical: .top))
        }
    }

    private var centred: Bool { measure.alignment == .center }

    private var picture: some View {
        let shape = RoundedRectangle(cornerRadius: measure.round ? measure.cover / 2 : SleeveMetric.corner, style: measure.round ? .circular : .continuous)
        return cover(measure.cover)
            .frame(width: measure.cover, height: measure.cover)
            .clipShape(shape)
            // The covers' inner edge everywhere in the app: a dark one must not melt into the page.
            .overlay { shape.strokeBorder(Color(token: SwiftlyDesignTokens.Palette.musicCoverEdge), lineWidth: CGFloat(SwiftlyDesignTokens.Touch.musicCoverEdgeWidth)) }
            .background {
                if measure.lifted {
                    shape.fill(Color.black).padding(1)   // token-lint: allow shadow caster, hidden by the cover
                        .shadow(color: Color.black.opacity(SleeveMetric.shadowOpacity), radius: SleeveMetric.shadowRadius, y: SleeveMetric.shadowY)   // token-lint: allow shadow colour
                }
            }
            .opacity(shapes.hidden && !shapes.picture ? 0 : 1)
            .accessibilityHidden(true)
    }

    @ViewBuilder private func lines(_ title: String) -> some View {
        if let over = text.over, !over.isEmpty {
            Text(verbatim: over)
                .growing(Theme.captionDefaultStep)
                .foregroundStyle(Theme.fontQuiet)
                .lineLimit(1)
                .padding(.top, SleeveMetric.overRise)
                .padding(.bottom, SleeveMetric.lineGap)
        }
        Text(verbatim: title)
            .font(Theme.titleLargeScaled)
            .tracking(Theme.lockTitle)
            .modifier(SleeveLineHeight(factor: SleeveMetric.titleLine))
            .foregroundStyle(Theme.font)
            .lineLimit(measure.titleLines)
            .truncationMode(.tail)
            .fixedSize(horizontal: false, vertical: true)
            .accessibilityAddTraits(.isHeader)
            .accessibilityIdentifier(text.titleID)
            .background { if measure.collapses { SleeveTitleFoot.reader } }
        if let line = text.line, !line.isEmpty {
            SleeveNames(line: line, names: text.names, openLine: text.openLine, lines: measure.lineLines)
                .padding(.top, SleeveMetric.lineGap)
        }
        Text(verbatim: text.facts.isEmpty ? " " : text.facts)
            .growing(Theme.smallStep)
            .foregroundStyle(Theme.fontQuiet)
            .lineLimit(measure.factLines)
            .fixedSize(horizontal: false, vertical: true)
            .accessibilityHidden(text.facts.isEmpty)
            .padding(.top, text.line?.isEmpty == false ? SleeveMetric.factGap : SleeveMetric.lineGap)
    }
}

extension AlbumSleeve where Below == EmptyView {
    init(text: SleeveText, measure: SleeveMeasure, @ViewBuilder cover: @escaping (CGFloat) -> Cover) {
        self.init(text: text, measure: measure, cover: cover, below: { EmptyView() })
    }
}

/// Measures of the template (iPhone, 402 wide).
enum SleeveMetric {
    static let cover: CGFloat = 216            // token-lint: allow template iPhone Album neu
    static let corner = SwiftlyTokens.Radius.tile
    static let coverGap: CGFloat = 20          // token-lint: allow template iPhone Album neu
    static let lineGap: CGFloat = 3            // token-lint: allow template iPhone Album neu
    static let factGap: CGFloat = 4            // token-lint: allow template iPhone Album neu
    /// The small line over a name stands a little nearer to the cover.
    static let overRise: CGFloat = -2          // token-lint: allow template iPhone Mix neu
    /// The heart on the cover of Lieblingssongs, for a side of 216.
    static let heart: CGFloat = 94             // token-lint: allow template iPhone Lieblingssongs neu
    static let buttonGap: CGFloat = 17         // token-lint: allow template iPhone Album neu
    /// 34 points for a line of 28.
    static let titleLine: CGFloat = 34.0 / 28  // token-lint: allow template iPhone Album neu
    /// The sound glyph on the field of a missing cover, for a side of 216.
    static let glyph: CGFloat = 72             // token-lint: allow template iPhone Album neu
    static let shadowRadius: CGFloat = 24      // token-lint: allow the big player's cover shadow
    static let shadowY: CGFloat = 12           // token-lint: allow the big player's cover shadow
    static let shadowOpacity: Double = 0.45    // token-lint: allow the big player's cover shadow
}

/// The field of a cover that does not exist: the quiet surface with the sound glyph, in proportion to its side.
struct SleeveNoCover: View {
    let side: CGFloat
    var symbol = NoCover.music

    var body: some View {
        let glyph = (side * SleeveMetric.glyph / SleeveMetric.cover).rounded()
        ZStack {
            // The template's grey (2A2A2E), as the nearest one the app has.
            Color(token: SwiftlyDesignTokens.Palette.surfacePressed)
            Image(icon: symbol, size: glyph).font(.system(size: glyph)).foregroundStyle(Theme.fontQuiet)
        }
        .frame(width: side, height: side)
    }
}

/// The artists' line. While it fits in one line every name is a button of its own; else a tap on the line offers them all.
struct SleeveNames: View {
    @Environment(\.sleeveLinePlace) private var place
    let line: String
    let names: [SleeveText.Name]
    let openLine: (() -> Void)?
    let lines: Int

    var body: some View {
        let parts = Self.parts(of: line, names: names.map(\.name))
        if names.count > 1, let parts {
            ViewThatFits(in: .horizontal) {
                HStack(spacing: 0) {
                    ForEach(Array(parts.enumerated()), id: \.offset) { _, part in
                        if let name = part.name { button(part.text, names[name].open) } else { words(part.text).accessibilityHidden(true) }
                    }
                }
                whole
            }
        } else { whole }
    }

    @ViewBuilder private var whole: some View {
        if let open = openLine ?? (names.count == 1 ? names[0].open : nil) {
            if let place {
                button(line, open).onGeometryChange(for: CGRect.self) { $0.frame(in: .global) } action: { place.frame = $0 }
            } else { button(line, open) }
        } else { words(line) }
    }

    private func words(_ text: String) -> some View {
        Text(verbatim: text).growing(Theme.bodyLargeStep).foregroundStyle(Theme.font).lineLimit(lines)
    }

    private func button(_ text: String, _ open: @escaping () -> Void) -> some View {
        Button(action: open) {
            // 44 pt high to hit without moving the lines around it.
            words(text).contentShape(Rectangle().inset(by: -SwiftlyTokens.Spacing.md))
        }
        .buttonStyle(SwiftlyWashPressStyle(.dim))
    }

    struct Part: Equatable {
        let text: String
        /// Which name it is; `nil` for the words between.
        let name: Int?
    }

    /// "A, B und C" cut into its names and the words between; `nil` when a name does not stand in the line.
    static func parts(of line: String, names: [String]) -> [Part]? {
        var out: [Part] = [], rest = line[...]
        for (index, name) in names.enumerated() {
            guard !name.isEmpty, let place = rest.range(of: name) else { return nil }
            if place.lowerBound > rest.startIndex { out.append(.init(text: solid(rest[..<place.lowerBound]), name: nil)) }
            out.append(.init(text: name, name: index))
            rest = rest[place.upperBound...]
        }
        if !rest.isEmpty { out.append(.init(text: solid(rest), name: nil)) }
        return out
    }

    /// Spaces that keep their width at the end of a text of its own.
    private static func solid(_ words: Substring) -> String { words.replacingOccurrences(of: " ", with: "\u{00A0}") }
}

/// The lines while the page loads, each in the height its text will have.
struct SleeveBars: View {
    let alignment: HorizontalAlignment
    /// The width of the lines.
    let whole: CGFloat
    /// Whether a line stands between the name and the facts (an artist has none).
    var line = true
    /// Whether a small line stands over the name (a mix).
    var over = false
    @Environment(\.sleeveShapes) private var shapes

    private func width(_ fixed: CGFloat, _ share: CGFloat) -> CGFloat { shapes.shares ? whole * share : fixed }

    var body: some View {
        VStack(alignment: alignment, spacing: 0) {
            if over { SwiftlySkeletonBar(width: width(80, 0.3), height: 12, fill: Theme.area).frame(height: 16).padding(.top, SleeveMetric.overRise).padding(.bottom, SleeveMetric.lineGap) }   // token-lint: allow template Album lädt
            SwiftlySkeletonBar(width: width(190, 0.7), height: 26, fill: Theme.area).frame(height: 34)   // token-lint: allow template Album lädt
            if line { SwiftlySkeletonBar(width: width(110, 0.4), height: 16, fill: Theme.area).frame(height: 22).padding(.top, SleeveMetric.lineGap) }   // token-lint: allow template Album lädt
            SwiftlySkeletonBar(width: width(160, 0.55), height: 12, fill: Theme.area).frame(height: 16).padding(.top, line ? SleeveMetric.factGap : SleeveMetric.lineGap)   // token-lint: allow template Album lädt
        }
        .opacity(shapes.hidden ? 0 : 1)
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(Text("Lädt"))
    }
}

/// The line height as a share of the type size, so it grows with the reader's type; before iOS 26 the typeface's own.
private struct SleeveLineHeight: ViewModifier {
    let factor: CGFloat

    func body(content: Content) -> some View {
        if #available(iOS 26.0, macOS 26.0, tvOS 26.0, *) { content.lineHeight(.multiple(factor: factor)) } else { content }
    }
}

/// Where the title ends inside the space `SleeveTitleFoot.space` the page names around its head: the small title may come into
/// the bar once the big one has left, with one line or with two.
struct SleeveTitleFoot: PreferenceKey {
    static let space = "sleeve-head"
    static let defaultValue: CGFloat = 0
    static func reduce(value: inout CGFloat, nextValue: () -> CGFloat) { value = max(value, nextValue()) }

    static var reader: some View {
        GeometryReader { box in Color.clear.preference(key: Self.self, value: box.frame(in: .named(space)).maxY) }
    }
}
