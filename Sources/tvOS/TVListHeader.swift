import SwiftUI
import SwiftlyDesign

// The heading over rows and the soft edge under a header: the Player's, also for Swiftly Music.

/// Heading above a group of rows. **Sentence case, not capitals**, the same
/// decision as on the iPhone: capitals are harder to read and need tracking to be
/// legible at all, and 21 pt above a group whose rows carry 30 was quieter than
/// what it heads. At three meters that counts double.
struct GroupsTitle: View {
    let text: LocalizedStringKey
    var body: some View {
        Text(text)
            .font(Theme.rail)
            .tracking(Theme.lockRail)
            .foregroundStyle(Theme.font)
            .padding(.leading, SwiftlyTokens.TV.Spacing.md)
            .padding(.bottom, SwiftlyTokens.TV.Spacing.sm)
    }
}

extension View {
    /// For a list that sits under a header and has `scrollClipDisabled` (the focus ring needs room outside the
    /// rows): the list starts `height` below the header and fades out in that strip, so a scrolled row never runs
    /// over the header. Sides and bottom stay open for the ring (`bottom`: how far; a list inside a box must not run past the box).
    func fadesUnderHeader(_ height: CGFloat = 36, bottom: CGFloat = Theme.edgePage, top: CGFloat = 0) -> some View {
        padding(.top, height)
            .mask {
                VStack(spacing: 0) {
                    Rectangle().fill(.black).frame(height: top)
                    LinearGradient(colors: [.clear, .black], startPoint: .top, endPoint: .bottom)
                        .frame(height: height)
                    Rectangle().fill(.black)
                }
                .padding(.horizontal, -Theme.edgePage)
                .padding(.top, -top)
                .padding(.bottom, -bottom)
            }
    }
}
