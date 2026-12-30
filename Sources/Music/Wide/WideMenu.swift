import SwiftlyDesign
import SwiftUI

/// **One level of a wide menu**, read afresh whenever something it shows changes.
struct WideMenuLevel {
    var title: String?
    var rows: [SwiftlyMenuRowSpec]
    /// Rows in the accent: what is on or chosen.
    var lit: Set<String> = []
    /// Glyphs of the rows that lead to a level.
    var symbols: [String: String] = [:]
    /// A countdown stands in it: read again every second.
    var counts = false
    /// What stands over the rows and never scrolls (the accounts), with its height.
    var head: (view: AnyView, height: CGFloat)?
    /// What stands under the rows and never scrolls (AirPlay, the volume).
    var foot: AnyView?
    /// A row was chosen. It closes the menu itself (`WideMenuState.leave`) or opens the next level.
    let choose: @MainActor (String) -> Void
}

/// Which edge of the button the menu keeps to.
enum WideMenuEdge { case leading, middle, trailing }

/// **The menu that stands at a button now**; one for the whole app, drawn by `WideMenuHost`.
@MainActor
@Observable
final class WideMenuState {
    static let shared = WideMenuState()

    struct Request: Identifiable {
        let id = UUID()
        /// The button, in the window's coordinates.
        let anchor: CGRect
        let edge: WideMenuEdge
        let width: CGFloat
        /// "" is the first level.
        let level: @MainActor (String) -> WideMenuLevel
        let closed: @MainActor () -> Void
    }

    /// Kept while the menu goes, so its rows do not vanish on the way.
    private(set) var request: Request?
    private(set) var opened = false
    @ObservationIgnored let navigator = SwiftlyMenuNavigator()

    func open(at anchor: CGRect, edge: WideMenuEdge = .trailing, width: CGFloat = WideMetric.menu, level: @escaping @MainActor (String) -> WideMenuLevel,
              closed: @escaping @MainActor () -> Void = {}) {
        if opened { request?.closed() }
        navigator.reset()
        request = Request(anchor: anchor, edge: edge, width: width, level: level, closed: closed)
        opened = true
    }

    func close() {
        guard opened, let going = request else { return }
        opened = false
        going.closed()
        Task {
            try? await Task.sleep(for: .milliseconds(250))   // token-lint: allow longer than the menu takes to go
            if !opened, request?.id == going.id { request = nil }
        }
    }

    /// Closes, then does what the row says.
    func leave(_ run: () -> Void) {
        close()
        run()
    }
}

/// **Draws the menu over everything of its window**: under the button, over it where there is no room below. A click beside it
/// or Escape closes it. The shell has one, the iPad's big player another; only the one in front is `awake`.
struct WideMenuHost: View {
    var awake = true
    private let state = WideMenuState.shared

    var body: some View {
        ZStack {
            if awake, let request = state.request {
                WideMenuStage(request: request, opened: state.opened, navigator: state.navigator) { state.close() }
                    .id(request.id)
            }
        }
        .onChange(of: awake) { _, on in if !on { state.close() } }
    }
}

private struct WideMenuStage: View {
    let request: WideMenuState.Request
    let opened: Bool
    let navigator: SwiftlyMenuNavigator
    let close: () -> Void
    /// The menu appears one frame after it is there, so opening animates as closing does.
    @State private var shown = false
    @Environment(\.swiftlyGlobalScale) private var scale

    private typealias M = SwiftlyMenuMetric

    var body: some View {
        GeometryReader { box in
            let place = place(in: box)
            ZStack(alignment: .topLeading) {
                Color.clear
                    .contentShape(Rectangle())
                    .ignoresSafeArea()
                    .onTapGesture(perform: close)
                    .accessibilityElement()
                    .accessibilityLabel(Text("Schließen"))
                    .accessibilityAddTraits(.isButton)
                    .accessibilityAction { close() }
                SwiftlyMenuBox(navigator: navigator, width: place.width, maxHeight: place.most) {
                    WideMenuLevelView(request: request, id: "", navigator: navigator)
                } pushed: { id in
                    WideMenuLevelView(request: request, id: id, navigator: navigator)
                }
                .modifier(WideMenuAppear(shown: shown, up: place.up, x: place.from))
                .frame(height: place.up ? max(place.y, 0) : nil, alignment: .bottom)
                .offset(x: place.x, y: place.up ? 0 : place.y)
            }
            .onChange(of: box.size) { close() }   // the button has moved
        }
        .allowsHitTesting(opened)
        .animation(shown ? SwiftlyMenuMotion.open : SwiftlyMenuMotion.close, value: shown)
        .onAppear { shown = opened }
        .onChange(of: opened) { _, on in shown = on }
        .swiftlyEscapeLayer(close)
        .background { WideMenuKeys(navigator: navigator, active: opened).accessibilityHidden(true) }
        .accessibilityElement(children: .contain)
        .accessibilityAddTraits(.isModal)
        .accessibilityAction(.escape, close)
        .accessibilityIdentifier("wide-menu")
    }

    /// `y` is the menu's top edge, or its bottom edge where it opens upwards; `from` the button's middle as a share of its width.
    private struct Place {
        let x: CGFloat
        let y: CGFloat
        let width: CGFloat
        let most: CGFloat
        let up: Bool
        let from: CGFloat
    }

    private func place(in box: GeometryProxy) -> Place {
        let origin = box.frame(in: .global).origin
        // The window's coordinates are the scaled picture's, the layout's are not.
        let at = CGRect(x: (request.anchor.minX - origin.x) / scale, y: (request.anchor.minY - origin.y) / scale,
                        width: request.anchor.width / scale, height: request.anchor.height / scale)
        let width = SwiftlyMenuSizing.boxWidth(safeWidth: box.size.width, preferred: request.width)
        let wanted = switch request.edge {
        case .leading: at.minX
        case .middle: at.midX - width / 2
        case .trailing: at.maxX - width
        }
        let x = max(min(wanted, box.size.width - M.margin - width), M.margin)
        let below = box.size.height - M.margin - at.maxY - M.gap, above = at.minY - M.gap - M.margin
        let up = Self.height(request.level("")) > below && above > below
        return Place(x: x, y: up ? at.minY - M.gap : at.maxY + M.gap, width: width,
                     most: max(up ? above : below, M.row * 3 + 2 * M.boxPad),   // token-lint: allow never less than three rows
                     up: up, from: min(max((at.midX - x) / max(width, 1), 0), 1))
    }

    /// What the first level needs, from its rows; only to choose between down and up.
    private static func height(_ level: WideMenuLevel) -> CGFloat {
        let rows = level.rows.reduce(CGFloat(0)) { sum, row in
            if case .divider = row { sum + SwiftlyTokens.Spacing.lg } else { sum + M.row }
        }
        return rows + (level.head?.height ?? 0) + (level.foot == nil ? 0 : 2 * M.row) + 2 * M.boxPad
    }
}

/// Grows out of its button and goes back into it.
private struct WideMenuAppear: ViewModifier {
    let shown: Bool
    let up: Bool
    let x: CGFloat

    func body(content: Content) -> some View {
        if Theme.motionReduced { content.swiftlyFade(shown) } else {
            content
                .scaleEffect(shown ? 1 : (WideMetric.desktop ? 0.96 : SwiftlyTokens.Motion.menu.scale ?? 1), anchor: UnitPoint(x: x, y: up ? 1 : 0))   // token-lint: allow template: menu at the pointer
                .offset(y: shown ? 0 : (up ? 1 : -1) * SwiftlyMenuMetric.enterOffset)
                .swiftlyFade(shown)
        }
    }
}

/// One level in a body of its own, so what it reads redraws only it.
private struct WideMenuLevelView: View {
    let request: WideMenuState.Request
    let id: String
    let navigator: SwiftlyMenuNavigator
    @State private var foot: CGFloat = 0
    @Environment(\.swiftlyMenuMaxHeight) private var most

    var body: some View {
        let level = request.level(id)
        if level.counts {
            TimelineView(.periodic(from: .now, by: 1)) { _ in rows(request.level(id)) }
        } else { rows(level) }
    }

    private func rows(_ level: WideMenuLevel) -> some View {
        VStack(spacing: 0) {
            if let over = level.head { over.view.frame(height: over.height) }
            SwiftlyMenuLevelView(spec: SwiftlyMenuLevelSpec(id: id, backTitle: level.title, rows: (level.title == nil ? [] : [.divider]) + level.rows)) { action in
                switch action {
                case .back: navigator.pop()
                case .select(let row): level.choose(row)
                default: break
                }
            }
            .environment(\.swiftlyMenuLit, level.lit)
            .environment(\.swiftlyMenuSymbols, level.symbols)
            .environment(\.swiftlyMenuMaxHeight, max(most - foot - (level.head?.height ?? 0), SwiftlyMenuMetric.row))
            if let under = level.foot {
                under.onGeometryChange(for: CGFloat.self, of: \.size.height) { foot = $0 }
            }
        }
    }
}

/// **A button that opens a menu at itself.** It asks for its place only when it is pressed, so a list of a thousand costs nothing.
/// The caller gives it its size.
struct WideMenuButton<Label: View, Style: ButtonStyle>: View {
    let style: Style
    /// The word a proof run opens it by (`-MusicProofMenu page|player`).
    var proof: String?
    let open: (CGRect) -> Void
    @ViewBuilder let label: () -> Label
    @Environment(\.wideMenuOver) private var over
    @Environment(\.swiftlyGlobalScale) private var scale

    var body: some View {
        GeometryReader { box in
            Button { open(over.anchor(box.frame(in: .global), scale: scale)) } label: {
                label().frame(width: box.size.width, height: box.size.height).contentShape(Rectangle())
            }
            .buttonStyle(style)
            #if DEBUG
            .task {
                guard let proof, UserDefaults.standard.string(forKey: "MusicProofMenu") == proof else { return }
                try? await Task.sleep(for: .seconds(3))
                if !Task.isCancelled { open(over.anchor(box.frame(in: .global), scale: scale)) }
            }
            #endif
        }
    }
}

/// Where a button of its own size stands, read when it is pressed. Not observed: it changes with every scroll.
@MainActor
final class WideMenuPlace {
    fileprivate(set) var frame = CGRect.zero
}

extension EnvironmentValues {
    /// The bar whose buttons open menus: they stand clear of all of it, not only of the button.
    @Entry var wideMenuOver: WideMenuPlace?
}

extension WideMenuPlace? {
    /// The button's sides with the bar's top and bottom, so the menu stands `Spacing.sm` from the bar.
    @MainActor func anchor(_ button: CGRect, scale: CGFloat) -> CGRect {
        guard let bar = self?.frame, !bar.isEmpty else { return button }
        let more = (SwiftlyTokens.Spacing.sm - SwiftlyMenuMetric.gap) * scale
        return CGRect(x: button.minX, y: bar.minY - more, width: button.width, height: bar.height + 2 * more)
    }
}

extension View {
    func wideMenuPlace(_ place: WideMenuPlace) -> some View {
        onGeometryChange(for: CGRect.self) { $0.frame(in: .global) } action: { place.frame = $0 }
    }
}
