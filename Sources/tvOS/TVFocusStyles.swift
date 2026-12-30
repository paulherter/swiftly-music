import SwiftUI
import SwiftlyDesign

// The Apple TV focus looks without the app model, so Swiftly Music draws with the same ones.

// MARK: - Focus in custom button styles

/// Why `@Environment(\.isFocused)` and not `@FocusState`:
///
/// `FocusState` belongs to the view that holds it, so a style reused on every page would
/// need each page to keep and pass down its own flag. `isFocused` lives in the environment
/// of the button itself, and SwiftUI sets it exactly where `makeBody` runs, so the style
/// knows by itself.
///
/// The detour through an inner view is needed: `makeBody` is a function, not a view, and
/// `@Environment` read there stays empty.

/// The tile: it grows when focused. Nothing else.
///
/// Two earlier attempts were off, an accent ring and then a gray surface around it. Both
/// **added** something to the tile, and both looked clean on two single tiles but muddy in
/// a row with six neighbors.
///
/// What remains is distance: the focused tile stands closer. It is also the only option
/// that needs no decoration, and the design says the artwork should be the only color in
/// the room.
///
/// Explicitly not `.buttonStyle(.card)`: Apple's card brings shadow, parallax and a flash. Tiles show focus with
/// their own growth (1.10), edge of light and sheen sweep, drawn by `SwiftlyTile` (`.tv`).
struct TileStyle: ButtonStyle {  // lint-components: allow tv focus style, package tv mode pending
    /// For labels that are not a `SwiftlyTile` (look and plan choices): they have no focused look of their own,
    /// so the style lifts and magnifies them as before.
    var lifts = false

    func makeBody(configuration: Configuration) -> some View {
        ContentBody(configuration: configuration, lifts: lifts)
    }

    private struct ContentBody: View {
        let configuration: ButtonStyleConfiguration
        let lifts: Bool
        @Environment(\.isFocused) private var focus
        @Environment(\.tilePreload) private var preload

        var body: some View {
            configuration.label
                // The focused look (scale, soft shadow, caption) is the tile's own (`SwiftlyTile`, size .tv).
                .lift(lifts && focus)
                .scaleEffect(lifts && focus ? Theme.focusMagnifier : 1)
                .animation(Theme.focusAnimation, value: focus)
                // **Fetch the series state before the click**, debounced: swiping through a
                // row triggers nothing, while someone resting 150 ms on a tile usually has
                // the state by the time they press, and the series page's main button names
                // the right episode immediately.
                .task(id: focus) {
                    guard focus, let preload else { return }
                    try? await Task.sleep(for: .milliseconds(150))
                    guard !Task.isCancelled else { return }
                    await preload()
                }
        }
    }
}

extension View {
    /// **The one shadow of tvOS**, only while focused, and barely there: focus is shown by
    /// the white surface and the magnification, not by depth. Round 3 on the device: even
    /// `.2 / 16 / 6` read as heavy under the white player buttons, so this is all that is left.
    func lift(_ on: Bool) -> some View {
        self.shadow(color: .black.opacity(on ? 0.12 : 0), radius: 6, y: 2)
    }

    /// The one tvOS lift (`lift`). The design's `0 28 56 .6` read as heavy on the device.
    func settingsLift(_ on: Bool) -> some View {
        lift(on)
    }
}

extension TVSpec {
    /// The rest level of a small profile picture (header, account strip): the veil that opens on focus instead of a ring.
    /// (Not in `tv-spec.json`: Android TV dims through its own helper.)
    static let pictureDimIdle: Double = 0.22
}

extension View {
    /// **Focus on a picture (profile pictures, round or square): no ring, anywhere**.
    /// The same two signals the tiles give, lift (the soft shadow) and growth, and instead of an outline the picture
    /// brightens: it rests under a dark veil of `dim` strength that opens when focus arrives. One place for the profile
    /// picker, the header picture and the account strip; `TVSpec.pictureDimIdle` is the quiet rest level of the small
    /// ones, the picker passes its stronger one. The maintainers' Apple check fails on a focus-conditioned outline in `Sources/tvOS`.
    func pictureFocus<S: Shape>(_ on: Bool, shape: S, dim: Double, grow: CGFloat = Theme.focusMagnifierSmall) -> some View {
        self.overlay { shape.fill(Theme.reason.opacity(on ? 0 : dim)).allowsHitTesting(false) }
            .lift(on)
            .scaleEffect(on ? grow : 1)
            .animation(Theme.focusAnimation, value: on)
    }
}

extension EnvironmentValues {
    /// What a tile preloads while it holds focus. Set by `TileMenu`, read by
    /// `TileStyle`.
    @Entry var tilePreload: (@MainActor () async -> Void)? = nil
}

/// Focus on the profile picture.
///
/// `TileStyle` alone is not enough here: `focusMagnifier` (1.06) on 60 pt is four points, which is invisible from three
/// meters. Hence `focusMagnifierSmall`, and because an image cannot brighten like a tile surface, the picture rests under a
/// light veil that opens on focus (``View/pictureFocus(_:shape:dim:grow:)``). No ring, no accent.
struct ProfileStyle: ButtonStyle {  // lint-components: allow tv focus style, package tv mode pending
    func makeBody(configuration: Configuration) -> some View {
        ContentBody(configuration: configuration)
    }

    private struct ContentBody: View {
        let configuration: ButtonStyleConfiguration
        @Environment(\.isFocused) private var focus

        var body: some View {
            configuration.label
                .pictureFocus(focus, shape: Circle(), dim: TVSpec.pictureDimIdle)
        }
    }
}

// MARK: - Tab glyph

/// The glyph of a top tab: in the accent on the open tab (the iPad sidebar), dark with the label when focused.
struct TVTabGlyph: View {
    let image: Image
    let open: Bool
    @Environment(\.isFocused) private var focused
    var body: some View {
        // **Set as type, like the iPad sidebar** (`.font` at the glyph size, not stretched into the box): a symbol at
        // 44 pt draws about as tall as the 32 pt name, where a resized image filled all 44.
        let glyph = image.renderingMode(.template)
            .font(.app(size: SwiftlyTVLook.tabGlyph, weight: .regular))
            .frame(width: SwiftlyTVLook.tabGlyph, height: SwiftlyTVLook.tabGlyph)
            .accessibilityHidden(true)
        // Only the open tab at rest sets its own colour; otherwise the glyph takes the tab's label colour (dark on the
        // white focus surface). `.foreground` resolved to plain white there: white icons on white.
        if open && !focused { glyph.foregroundStyle(Theme.accent) } else { glyph }
    }
}
