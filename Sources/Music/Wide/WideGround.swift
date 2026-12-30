import SwiftlyDesign
import SwiftUI

/// What a page's ground is made of.
enum WideGroundLook: Equatable {
    case plain
    /// The soft light over a list page.
    case glow(Color)
    /// The colours of the cover, one address or the four of a mosaic; `near`: the other sizes of each.
    case covers([URL], near: [[URL]])
    /// The green of Lieblingssongs.
    case heart
}

/// **The one ground behind every page of the wide window.** It stands: pages slide, zoom and fade over it and bring none of
/// their own, so no page carries an edge along. A page only says which colour belongs to it (`wideGround`); the ground then
/// blends to the page on top. A colour nobody knows yet leaves the old one standing until it is there.
@MainActor @Observable
final class WideGrounds {
    private var place = Region.start
    private var paths: [Region: [MusicRoute]] = [:]
    private var looks: [String: WideGroundLook] = [:]
    private var scrolls: [String: CGFloat] = [:]
    private var away: Set<String> = []

    static func key(_ place: Region, _ route: MusicRoute?) -> String { "\(place)/" + (route.map { "\($0)" } ?? "") }

    /// The page on top.
    var top: String { Self.key(place, paths[place]?.last) }
    var look: WideGroundLook? { looks[top] }
    /// How far a page has scrolled: its light goes up with it.
    func scrolled(_ key: String) -> CGFloat { scrolls[key] ?? 0 }

    func set(_ look: WideGroundLook?, for key: String) {
        if let look, looks[key] != look { looks[key] = look }
    }

    func scroll(_ y: CGFloat, for key: String) {
        if scrolls[key] != y { scrolls[key] = y }
    }

    /// A page has left its top: the strip under the search row runs out into the dark, over the column beside the page as well.
    var faded: Bool { away.contains(top) }
    func fade(_ on: Bool, for key: String) {
        if on != away.contains(key) { if on { away.insert(key) } else { away.remove(key) } }
    }

    /// The shell says which place is shown and which pages stand on it.
    func stand(_ place: Region, _ path: [MusicRoute]) {
        // A page that is opened starts at its top. Not reset when it closes: its light is still seen while it passes over.
        let before = paths[place] ?? []
        for route in path where !before.contains(route) { 
            scrolls[Self.key(place, route)] = nil
            fade(false, for: Self.key(place, route))
        }
        paths[place] = path
        self.place = place
    }
}

extension EnvironmentValues {
    @Entry var wideGrounds: WideGrounds?
    @Entry var wideGroundKey: String?
}

/// Draws it, over the whole page area.
///
/// The colour passes straight from the old to the new one: every look is an opaque sheet, the new one fades in **on top** and
/// the old one lies still until it is covered. Fading the old one out as well showed the dark in between, and SwiftUI puts a
/// view that leaves behind its neighbours, so it was gone in one frame.
struct WideGroundView: View {
    let grounds: WideGrounds
    @State private var sheets = [Sheet(id: 0, look: .plain, page: "")]

    private struct Sheet: Identifiable {
        let id: Int
        let look: WideGroundLook
        /// The page whose scrolling moves the light.
        var page: String
    }

    private struct Wanted: Equatable {
        let look: WideGroundLook?
        let page: String
    }

    /// How the colour of a cover runs out into the dark, over the page's height.
    private static let run: CoverPageGround.Run = [(0, 0.18), (0.2, 0.42), (0.48, 0.9), (0.62, 1), (1, 1)]   // token-lint: allow template: album's ground

    var body: some View {
        ZStack(alignment: .top) {
            ForEach(sheets) { sheet in
                ZStack(alignment: .top) {
                    Theme.reason
                    surface(sheet)
                }
                .compositingGroup()
                .zIndex(Double(sheet.id))
                .transition(.asymmetric(insertion: .opacity, removal: .identity))
            }
        }
        .ignoresSafeArea()
        .allowsHitTesting(false)
        .accessibilityHidden(true)
        .task(id: Wanted(look: grounds.look, page: grounds.top)) {
            let page = grounds.top
            guard let wanted = grounds.look, let last = sheets.last else { return }
            if wanted == last.look, grounds.scrolled(page) == grounds.scrolled(last.page) {
                // The same colour at the same height: the sheet only changes its page.
                sheets[sheets.count - 1].page = page
                return
            }
            // A cover's ground is made first; until then the old colour stays.
            if case .covers(let urls, let near) = wanted, CoverPageGrounds.shared.known(urls) == nil {
                let made = await CoverPageGrounds.shared.make(urls, near: near)
                guard !Task.isCancelled else { return }
                if made == nil { blend(to: .plain, of: page); return }
            }
            blend(to: wanted, of: page)
        }
    }

    private func blend(to look: WideGroundLook, of page: String) {
        let id = (sheets.last?.id ?? 0) + 1
        // `.removed`: only once it really covers; a spring counts as done a little before.
        withAnimation(SwiftlyMotion.animation(.backdrop, reduceMotion: Theme.motionReduced), completionCriteria: .removed) {
            sheets.append(Sheet(id: id, look: look, page: page))
        } completion: {
            sheets.removeAll { $0.id < id }
        }
    }

    @ViewBuilder private func surface(_ sheet: Sheet) -> some View {
        switch sheet.look {
        case .plain: Color.clear
        case .glow(let tone): WideGlowSurface(grounds: grounds, page: sheet.page, tone: tone)
        case .covers(let urls, _):
            GeometryReader { box in CoverPageGround(covers: urls, height: box.size.height, spread: box.size.height, run: Self.run) }
        case .heart:
            LinearGradient(stops: Self.run.map { .init(color: LibraryMetric.heartColors[0].mix(with: Theme.reason, by: $0.dark), location: $0.at) },
                           startPoint: .top, endPoint: .bottom)
        }
    }
}

/// The only part that is drawn again while a page scrolls.
private struct WideGlowSurface: View {
    let grounds: WideGrounds
    let page: String
    let tone: Color

    var body: some View {
        SwiftlyPageBackdrop(.home, scrolled: grounds.scrolled(page), glow: SwiftlyBackdropGlow(tone: tone, strength: SwiftlyTokens.Glow.content))
    }
}

extension WideGroundLook {
    /// The light of a list page out of its first covers; `nil` while none of their colours is known.
    @MainActor static func glow(of tintKeys: [String]) -> WideGroundLook? {
        CoverGlow.tone(of: CoverGlow.strongest(tintKeys.map { CoverTintFeeder.shared.tint(for: $0) })).map { .glow($0) }
    }
}

// MARK: - The page's side

extension View {
    /// The ground that belongs to this page; `nil`: not known yet. A page outside the wide window gets the plain dark one.
    func wideGround(_ look: WideGroundLook?) -> some View { modifier(WideGroundPart(look: look)) }

    /// On a list page's scroll view: its light goes up with the page.
    func wideGroundScroll() -> some View { modifier(WideGroundScroll()) }

    /// A page of the wide window's stacks: see-through, over the one ground. `SwiftlyMacPush` fades from one to the next.
    func wideStands(_ place: Region, _ route: MusicRoute?, on grounds: WideGrounds) -> some View {
        modifier(WideStands(place: place, route: route, grounds: grounds))
    }
}

private struct WideGroundPart: ViewModifier {
    let look: WideGroundLook?
    @Environment(\.wideGrounds) private var grounds
    @Environment(\.wideGroundKey) private var key

    func body(content: Content) -> some View {
        content
            .background { if grounds == nil { Theme.reason.ignoresSafeArea() } }
            .onChange(of: look, initial: true) { _, look in if let key { grounds?.set(look, for: key) } }
    }
}

private struct WideGroundScroll: ViewModifier {
    @Environment(\.wideGrounds) private var grounds
    @Environment(\.wideGroundKey) private var key

    func body(content: Content) -> some View {
        content.onScrollGeometryChange(for: CGFloat.self) { geometry in
            // By 300 points the light is gone; in steps of 12, as `CoverGlow`.
            (min(max(geometry.contentOffset.y + geometry.contentInsets.top, 0), 300) / 12).rounded() * 12   // token-lint: allow as CoverGlow
        } action: { _, new in
            if let key { grounds?.scroll(new, for: key) }
        }
    }
}

private struct WideStands: ViewModifier {
    let place: Region
    let route: MusicRoute?
    let grounds: WideGrounds

    func body(content: Content) -> some View {
        content
            .environment(\.wideGrounds, grounds)
            .environment(\.wideGroundKey, WideGrounds.key(place, route))
            .containerBackground(.clear, for: .navigation)
    }
}
