import SwiftlyDesign
import SwiftUI

extension SwiftlyMiniLook {
    /// Music's own look of the mini player: its right button plays the next song, so it carries the skip sign and not
    /// the fast-forward sign the shared part shows by default. The left button has the matching sign already.
    @MainActor static let music = SwiftlyMiniLook(icon: { name in
        name == "forward.fill" ? Image("icon.skip-forward.fill") : SwiftlyMiniGlyph.image(name)
    })
    /// Plain glass, a little clearer than the Player's, in no colour of the cover: some covers dyed it a red or green that fits
    /// nothing around it.
    static let musicVeil = 0.55   // token-lint: allow Music's share of glass.mini
}
