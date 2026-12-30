import SwiftlyDesign
import SwiftUI
import UIKit

/// **The keys of an open wide menu**: up and down move the highlight, Return and Space choose, right and left go into a level and
/// back. They go to the menu before anything else, so Space does not pause the music meanwhile. Escape is the shell's
/// (`EscapeLayers`). Someone who is typing keeps the keyboard: then the menu is left to the pointer.
struct WideMenuKeys: UIViewRepresentable {
    let navigator: SwiftlyMenuNavigator
    let active: Bool

    func makeUIView(context: Context) -> Catcher { Catcher() }

    func updateUIView(_ view: Catcher, context: Context) {
        view.navigator = navigator
        view.active = active
        view.settle()
    }

    final class Catcher: UIView {
        var navigator: SwiftlyMenuNavigator?
        var active = false

        override var canBecomeFirstResponder: Bool { active }

        override func didMoveToWindow() {
            super.didMoveToWindow()
            settle()
        }

        func settle() {
            guard window != nil else { return }
            if active, !isFirstResponder, !Self.isTyping { becomeFirstResponder() }
            if !active, isFirstResponder { resignFirstResponder() }
        }

        override var keyCommands: [UIKeyCommand]? {
            let keys: [String] = [UIKeyCommand.inputUpArrow, UIKeyCommand.inputDownArrow, UIKeyCommand.inputLeftArrow, UIKeyCommand.inputRightArrow, " "]
            return keys.map {
                let command = UIKeyCommand(input: $0, modifierFlags: [], action: #selector(pressed(_:)))
                command.wantsPriorityOverSystemBehavior = true
                return command
            }
        }

        /// Return and the number pad's Enter, taken as the keys themselves: they are two keys and one meaning.
        override func pressesBegan(_ presses: Set<UIPress>, with event: UIPressesEvent?) {
            let chosen = presses.contains { $0.key.map { [.keyboardReturnOrEnter, .keypadEnter].contains($0.keyCode) } ?? false }
            if active, chosen, navigator?.press(.enter) == true { return }
            super.pressesBegan(presses, with: event)
        }

        @objc private func pressed(_ command: UIKeyCommand) {
            let key: SwiftlyMenuNavigator.Key = switch command.input {
            case UIKeyCommand.inputUpArrow: .up
            case UIKeyCommand.inputDownArrow: .down
            case UIKeyCommand.inputLeftArrow: .left
            case UIKeyCommand.inputRightArrow: .right
            default: .enter
            }
            navigator?.press(key)
        }

        /// Whether a text field has the keyboard now.
        private static var isTyping: Bool {
            found = nil
            UIApplication.shared.sendAction(#selector(UIResponder.wideMenuFirst), to: nil, from: nil, for: nil)
            return found is UITextInput
        }

        fileprivate static weak var found: UIResponder?
    }
}

private extension UIResponder {
    /// Sent to nobody in particular it reaches the first responder.
    @objc func wideMenuFirst() { WideMenuKeys.Catcher.found = self }
}
