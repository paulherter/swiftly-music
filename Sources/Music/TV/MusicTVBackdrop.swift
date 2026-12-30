import SwiftUI
import SwiftlyDesign
import SwiftlyMusicCore

// **The ground stands.** All pages lie over one and the same ground: a page never brings one along that would move or fade with
// it, it only says which colours it wants (`MusicTVBackdropTeller`), and these pass over with the `backdrop` role. Until a page
// knows its colours, the ones before it stay.

/// What the ground shows.
enum MusicTVBackdropLook: Equatable {
    /// Start: a dark tone from the top, the cover's colours at the right.
    case start(tone: Color, wash: UIImage?)
    /// The pages with a list: a glow at the top. `nil`: the page has no colour of its own.
    case glow(Color?)
    /// The detail pages: the cover's colours all over, a cover that is missing, the heart's own.
    case cover(UIImage), bare, heart

    /// The same picture, at most in another tone: it changes in place instead of being laid over.
    fileprivate func isPicture(of other: Self) -> Bool {
        switch (self, other) {
        case (.start(_, let one), .start(_, let two)): one === two
        case (.glow, .glow): true
        default: self == other
        }
    }
}

@MainActor
@Observable
final class MusicTVBackdrop {
    static let shared = MusicTVBackdrop()

    private(set) var look: MusicTVBackdropLook?
    /// Counts the pictures; each one lies over the one before it.
    private(set) var turn = 0

    func show(_ wanted: MusicTVBackdropLook) {
        var new = wanted
        if case .glow(nil) = wanted {
            if case .glow = look { return }
            new = .glow(MusicTVTone.start ?? Theme.reason)
        }
        guard new != look else { return }
        withAnimation(Theme.motion(SwiftlyMotion.animation(.backdrop))) {
            if look.map({ new.isPicture(of: $0) }) != true { turn += 1 }
            look = new
        }
    }
}

/// The ground itself. The root and every page on the stack draw it, all of them the same, so it stands while pages change.
struct MusicTVBackdropLayer: View {
    var body: some View {
        let stage = MusicTVBackdrop.shared
        ZStack {
            Theme.reason
            if let look = stage.look {
                MusicTVBackdropPicture(look: look)
                    .id(stage.turn)
                    // The new one fades in over the old one, which stays until then: no dip into the dark between two.
                    .transition(.asymmetric(insertion: .opacity, removal: .modifier(active: MusicTVUnder(share: 1), identity: MusicTVUnder(share: 0))))
                    .zIndex(Double(stage.turn))
            }
        }
        .ignoresSafeArea()
        .allowsHitTesting(false)
        .accessibilityHidden(true)
    }
}

/// Stays as it is until the change is over.
private struct MusicTVUnder: ViewModifier, Animatable {
    var share: Double
    nonisolated var animatableData: Double {
        get { share }
        set { share = newValue }
    }

    func body(content: Content) -> some View { content.opacity(share < 1 ? 1 : 0) }
}

private struct MusicTVBackdropPicture: View {
    let look: MusicTVBackdropLook

    var body: some View {
        switch look {
        case .start(let tone, let wash): MusicTVStartGround(tone: tone, wash: wash)
        case .glow(let tone): MusicTVGlow(tone: tone ?? Theme.reason)
        case .cover(let wash): MusicTVGround(wash: wash, missing: false, shade: MusicTVSpec.albumShade)
        case .bare: MusicTVGround(wash: nil, missing: true, shade: MusicTVSpec.albumShade)
        case .heart: MusicTVGround(wash: nil, missing: false, shade: MusicTVSpec.albumShade, heart: true)
        }
    }
}

/// The dark tone behind the top bar of a list page: brightest in the middle, half as bright at the sides.
private struct MusicTVGlow: View {
    let tone: Color

    var body: some View {
        let black = SwiftlyTokens.Colors.baseBlack.color
        let reach = MusicTVSpec.pageGlowReach
        ZStack(alignment: .top) {
            Theme.reason
            // The colour under a mask: a colour passes over into the next one, a gradient may not.
            tone
                .mask {
                    EllipticalGradient(colors: [black, black.opacity(0)], center: .top, startRadiusFraction: 0, endRadiusFraction: reach)
                }
                .frame(height: MusicTVSpec.pageGlow / reach)
        }
    }
}

private struct MusicTVStartGround: View {
    let tone: Color
    let wash: UIImage?

    var body: some View {
        let black = SwiftlyTokens.Colors.baseBlack.color
        ZStack(alignment: .topTrailing) {
            Theme.reason
            tone.mask { LinearGradient(colors: [black, black.opacity(0)], startPoint: .top, endPoint: .bottom) }
            if let wash {
                CoverGroundView(wash: wash)
                    .frame(width: MusicTVSpec.washWidth, height: MusicTVSpec.washHeight)
                    .swiftlyBackdropFade(.side)
            }
        }
    }
}

// MARK: - What a page says

/// Tells the ground what this page wants, whenever it comes to the front or its colours change. Draws nothing.
struct MusicTVBackdropTeller: View {
    /// `nil`: not known yet, the ground stays as it is.
    let look: MusicTVBackdropLook?
    /// A page that stays alive behind another one keeps silent.
    var front = true
    @State private var stands = false

    var body: some View {
        Color.clear
            .allowsHitTesting(false)
            .accessibilityHidden(true)
            .onAppear {
                stands = true
                if front { tell(look) }
            }
            .onDisappear { stands = false }
            .onChange(of: look) { _, now in if front, stands { tell(now) } }
            .onChange(of: front) { _, now in if now { tell(look) } }
    }

    private func tell(_ look: MusicTVBackdropLook?) {
        if let look { MusicTVBackdrop.shared.show(look) }
    }
}

/// The ground of a page on the stack: the one all pages share, and what this page wants of it.
struct MusicTVPageGround: View {
    let look: MusicTVBackdropLook?

    var body: some View {
        ZStack {
            MusicTVBackdropLayer()
            MusicTVBackdropTeller(look: look)
        }
    }
}

extension MusicTVCover {
    /// The ground made of this cover; `nil` while it is on its way.
    var look: MusicTVBackdropLook? {
        if missing { return .bare }
        return wash.map { .cover($0) }
    }
}

// MARK: - Tones

/// A cover's own hue, very dark.
@MainActor
enum MusicTVTone {
    static func color(_ tintKey: String?, value: Double) -> Color { known(tintKey, value: value) ?? Theme.reason }

    /// `nil` while the colour is not known.
    static func known(_ tintKey: String?, value: Double) -> Color? {
        guard let tint = CoverTintFeeder.shared.tint(for: tintKey) else { return nil }
        return dark(Color(red: Double(tint.mini.r) / 255, green: Double(tint.mini.g) / 255, blue: Double(tint.mini.b) / 255), value: value)   // token-lint: allow the cover's own tone from the core
    }

    /// The glow of a list page from its first cover.
    static func glow(_ tintKey: String?) -> Color? { known(tintKey, value: MusicTVSpec.pageGlowValue) }

    /// The glow of a page without a colour of its own: the first known one of Start, as on iPad and Mac.
    static var start: Color? {
        let rails = AppCore.shared.session.start.rails
        for item in rails.grid { if let tone = glow(item.tintKey) { return tone } }
        for tile in rails.rails.flatMap(\.tiles) { if let tone = glow(tile.tintKey) { return tone } }
        return nil
    }

    static func dark(_ color: Color, value: Double) -> Color {
        var hue: CGFloat = 0, saturation: CGFloat = 0, brightness: CGFloat = 0, alpha: CGFloat = 0
        guard UIColor(color).getHue(&hue, saturation: &saturation, brightness: &brightness, alpha: &alpha) else { return Theme.reason }
        return Color(hue: hue, saturation: saturation, brightness: value)   // token-lint: allow the cover's own tone, darkened
    }
}
