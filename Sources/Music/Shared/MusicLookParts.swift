import JellyfinKit
import SwiftlyDesign
import SwiftUI

// What Music's looks pages share on every device: the family's colours, the icon tile, the words, and how a look is put on.

extension SwiftlyLookColors {
    /// The colours of the worn look, as `Theme` hands them out.
    static var app: SwiftlyLookColors {
        SwiftlyLookColors(page: Theme.reason, surface: Theme.groupsArea, control: Theme.area, raised: Theme.raised,
                          text: Theme.font, quiet: Theme.fontQuiet, veryQuiet: Theme.fontVeryQuiet, line: Theme.line,
                          border: Theme.tileBorder, accent: Theme.accent, onAccent: Theme.onAccent)
    }
}

extension SwiftlyLookCard {
    /// The look's icon as a tile, with Music's own mark (`Looks.xcassets`).
    init(look: Look, size: CGFloat) { self.init(tile: Image(look.tileName), size: size, colors: .app) }
}

extension LookGlow {
    var name: String {
        switch self {
        case .none: String(localized: "Aus")
        case .off: String(localized: "Dynamisch")
        case .soft, .bright: String(localized: "Farbe")
        }
    }
}

extension LookEffects {
    /// The name of the season's switch: the extra the worn look brings.
    static func switchTitle(_ look: Look) -> Text {
        kind(of: look) == .snow ? Text("Schneefall") : Text("Fledermäuse und Spinnennetz")
    }
}

extension LookStore {
    /// Whether the look stands without the lock: the original, a gift, or any look of a supporter.
    func isOpen(_ look: Look) -> Bool {
        mayWear(LookSelection(lookID: look.id)) || (look.isGift && !owned.contains(look.id))
    }

    /// A tap on a look. The season's gift is picked up with it.
    @MainActor func pick(_ look: Look) {
        guard selection.look != look else { return }
        if look.isGift, !owned.contains(look.id) {
            Motion.recolor {
                endPreview()
                claim(look)
            }
        } else {
            put(on: selection.switching(to: look))
        }
    }

    /// What may be worn is kept, the app turns at once; anything else is only tried on while the page is open.
    @MainActor func put(on next: LookSelection) {
        Motion.recolor {
            if mayWear(next) {
                endPreview()
                choose(next)
            } else {
                if !isPreviewing { beginPreview() }
                // A look being tried shows in its own colour, as in the Player.
                var shown = next
                if shown.glow == nil || shown.glow == .off { shown.glow = .soft }
                tryOn(shown)
            }
        }
    }

    /// The page closes: what was only tried on goes, and the app icon follows what is worn (the system says so once, not per tap).
    @MainActor func leaveLooks() {
        if isPreviewing { Motion.recolor { endPreview() } }
        Task { await LookIcon.restore() }
    }
}
