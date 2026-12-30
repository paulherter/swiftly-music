import SwiftlyDesign
import SwiftUI

// The sign-in's field and its quiet link on Apple TV: the Player's, also for Swiftly Music.

// MARK: - Input field

/// A custom field, literally.
/// On tvOS a `TextField` cannot be tinted: the system draws a white capsule with glow
/// and shadow, and neither `.textFieldStyle(.plain)` nor `.focusEffectDisabled()` removes it.
/// So the real field sits invisibly on top: it takes focus, brings up the system keyboard
/// and holds the text, while only what we draw is visible. It must not go fully to zero
/// opacity, or SwiftUI drops it from the focus chain.
/// `keyboardType` does not exist here (iOS and Catalyst only), so the kind of input is
/// given via `textContentType`.
struct InputField: View {  // lint-components: allow tv composer with own look, package tv mode pending (name shared with other platforms)
    let placeholder: LocalizedStringKey
    @Binding var text: String
    var safe = false
    var content: UITextContentType?
    /// A symbol before the text (the design's globe, person, lock) and the semibold "big" weight of the address field.
    var icon: String?
    var big = false
    /// Shows a password's characters instead of dots (the eye on the sign-in page).
    var reveal = false
    /// Focus set from outside. Search needs it: the keyboard should open as soon as the area is open, without first focusing the field.
    var outer: FocusState<Bool>.Binding?
    var completion: () -> Void = {}

    @FocusState private var inner: Bool

    private var bound: FocusState<Bool>.Binding { outer ?? $inner }
    private var focus: Bool { bound.wrappedValue }

    var body: some View {
        ZStack(alignment: .leading) {
            RoundedRectangle(cornerRadius: Theme.corner, style: .continuous)
                .fill(focus ? Color.white : Theme.raised)


            HStack(spacing: SwiftlyTokens.TV.Spacing.sm) {
                if let icon { Image(icon: icon).font(.app(size: 34, weight: .medium)).foregroundStyle(focus ? Theme.reason.opacity(0.55) : Theme.fontVeryQuiet) }  // lint-components: allow tv type role pending (Design)
                label.font(big ? .app(size: 30, weight: .semibold) : Theme.body).lineLimit(1)
                Spacer(minLength: 0)
            }
            .padding(.horizontal, SwiftlyTokens.TV.Spacing.lg)

            // Invisible text, visible view. The real field sits behind the styled label. At 2 % opacity
            // its white system-size text still shimmered through; making only the text transparent
            // and keeping the layer opaque showed the background tvOS gives the field as a pill.
            // So both: the layer nearly invisible and the text transparent. It stays focusable, and
            // the visible text comes from `label`.
            inputField
                .foregroundStyle(.clear)
                .tint(.clear)
                .opacity(0.02)
                .padding(.horizontal, SwiftlyTokens.TV.Spacing.lg)
        }
        .frame(height: Theme.buttonHeight)
        .animation(Theme.focusAnimation, value: focus)
    }

    @ViewBuilder
    private var label: some View {
        if text.isEmpty {
            Text(placeholder)
                .foregroundStyle(focus ? Theme.reason.opacity(0.45) : Theme.fontVeryQuiet)
        } else {
            Text(safe && !reveal ? String(repeating: "\u{2022}", count: text.count) : text)
                .foregroundStyle(focus ? Theme.reason : Theme.font)
        }
    }

    @ViewBuilder
    private var inputField: some View {
        if safe {
            SecureField("", text: $text, onCommit: completion) // secure-swap-ok: `safe` is fixed for the life of the field, the dots are drawn by `label`
                .textContentType(content)
                .focused(bound)
        } else {
            TextField("", text: $text, onCommit: completion)
                .textContentType(content)
                .autocorrectionDisabled()
                .focused(bound)
        }
    }
}

/// A quiet text button in the accent colour; focus gives it the surface and the same lift as the other buttons.
struct TVQuietLinkStyle: ButtonStyle {  // lint-components: allow tv focus style, package tv mode pending
    func makeBody(configuration: Configuration) -> some View { Inner(configuration: configuration) }
    private struct Inner: View {
        let configuration: ButtonStyleConfiguration
        @Environment(\.isFocused) private var focus
        var body: some View {
            configuration.label
                .font(Theme.button).lineLimit(1)
                .foregroundStyle(focus ? Theme.reason : Theme.accent)
                .padding(.horizontal, SwiftlyTokens.TV.Spacing.titleGap).frame(height: Theme.buttonHeight)
                .background(focus ? Theme.font : Color.clear, in: RoundedRectangle(cornerRadius: Theme.corner, style: .continuous))
                .scaleEffect(configuration.isPressed ? 0.97 : (focus ? Theme.focusMagnifier : 1))
                .animation(Theme.reveal, value: focus)
        }
    }
}
