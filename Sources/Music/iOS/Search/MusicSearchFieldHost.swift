import SwiftlyDesign
import SwiftUI
import SwiftlyMusicCore

/// The search page's typed term and whether its field has the keyboard. The page reads it for the results; the field
/// itself is drawn by the root (`MusicSearchFieldHost`), so both share this one box.
@MainActor @Observable final class MusicSearchInput {
    var text = ""
    var focused = false
}

/// **The Player's floating field** (`SwiftlySearchField(.floating)`) for Suche, drawn by `MusicRoot` above the mini player
/// and the bar. Inside the page it lay under the bar's edge blur, which the root draws after every page, and its words
/// were blurred. At rest it keeps `float-gap` over the mini player
/// row; with the keyboard up it sits on the keyboard, the move on the sheet motion, like the Player's.
struct MusicSearchFieldHost: View {
    @Bindable var input: MusicSearchInput
    let model: SearchModel
    /// The page's room under its content (bar, mini player row and gap), the same number the page gets.
    let bottomClearance: CGFloat
    let wide: Bool
    @FocusState private var focused: Bool
    /// Height of the layer while the keyboard is down: the reference for how far the keyboard reaches (`fieldRest`). Only a keyboard
    /// that is really out keeps it: as the tallest height ever seen, a page laid out once without its safe area left the field on the bar.
    @State private var roomWithoutKeyboard: CGFloat = 0
    @State private var room: CGFloat = 0
    @State private var keyboardOut = false

    /// Room under the field in a layer `height` tall that stops at the keyboard. Read in the same layout pass as the
    /// keyboard inset (as the Player's `fieldRest`), so there is no padding animation of its own to fight the system curve.
    private func fieldRest(height: CGFloat) -> CGFloat {
        let rest = bottomClearance - Theme.edgeSpacing + SwiftlyTokens.Spacing.floatGap
        let keyboard = max(roomWithoutKeyboard - height, 0)
        return max(rest - keyboard, SwiftlyTokens.Spacing.sm)
    }

    var body: some View {
        GeometryReader { layer in
            field(room: layer.size.height)
                .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .bottom)
                .onChange(of: layer.size.height, initial: true) { _, h in
                    room = h
                    roomWithoutKeyboard = keyboardOut ? max(roomWithoutKeyboard, h) : h
                }
        }
        .onReceive(NotificationCenter.default.publisher(for: UIResponder.keyboardWillShowNotification)) { _ in keyboardOut = true }
        .onReceive(NotificationCenter.default.publisher(for: UIResponder.keyboardDidHideNotification)) { _ in
            keyboardOut = false
            roomWithoutKeyboard = room
        }
        .onChange(of: focused) { _, now in if input.focused != now { input.focused = now } }
        .onChange(of: input.focused, initial: true) { _, wanted in if focused != wanted { focused = wanted } }
    }

    private func field(room: CGFloat) -> some View {
        SwiftlySearchField(.floating, text: $input.text, placeholder: Text("Songs, Alben und Künstler"),
                           clearLabel: Text("Eingabe löschen"),
                           icon: Image(icon: "magnifyingglass", size: SwiftlyTokens.TypeScale.labelField.size),
                           clearIcon: Image(icon: "xmark.circle.fill", size: SwiftlyTokens.TypeScale.labelField.size),
                           focused: $focused) { model.submit() }
            .environment(\.swiftlyTypeface, .app)
            .frame(maxWidth: wide ? Theme.readWidth : .infinity)
            .padding(.horizontal, Theme.margin(wide: false))
            .padding(.bottom, fieldRest(height: room))
            // On the keyboard the bar's veil is gone: the same bottom blur stands behind the field, so the page does not show through.
            .background(alignment: .bottom) {
                SwiftlyEdgeBlur(.bottom)
                    .frame(height: Theme.stripHeight)
                    .opacity(focused ? 1 : 0)
                    .animation(Theme.sheetMotion, value: focused)   // opacity only; the field's own move is the keyboard's
                    .allowsHitTesting(false)
            }
    }
}
