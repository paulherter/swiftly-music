import SwiftUI
import SwiftlyDesign
import SwiftlyMusicCore

// The centred-cover page: only a book (`AudiobookScreen`) is still built like this. Every other content page is
// `MusicContentPage`.

/// Measures of the centred-cover page.
enum AlbumMetric {
    static let cover: CGFloat = 256          // token-lint: allow centred cover
    static let coverCorner: CGFloat = 20     // token-lint: allow radius.cover-big, no token yet
    static let headGap: CGFloat = 20         // token-lint: allow head gap
    static let headTop: CGFloat = 8          // token-lint: allow head top
    static let textGap: CGFloat = 4          // token-lint: allow title/artist/facts gap
    static let rowHeight: CGFloat = 44       // token-lint: allow chapter row
    static let rowGap: CGFloat = 12          // token-lint: allow chapter row gap
    static let numberWidth: CGFloat = 28     // token-lint: allow chapter number column
}

/// The wash under the status bar. With the cover's address it is the shared multi-colour mood mesh of the core
/// (`MoodReason`, the same part as the Player's detail pages): the cover's hues across the page, running out into
/// `Theme.reason` over a long smooth curve, so no band and no straight line. Without an address (or while the
/// tint is missing) it stays the two-tone gradient of the tint.
struct AlbumWash: View {
    let tint: CoverTint?
    var cover: URL?

    /// The head of the page above the run-out: the mesh's colour is full over this height.
    static let since: CGFloat = 320   // token-lint: allow album head height, wash mesh

    /// The wash is drawn over a clear layer that takes the page's size: the backdrop's own height (the cover image, the
    /// mood mesh) may exceed the screen, and as a sibling in the page's ZStack it would grow the stack and push the nav row
    /// and the list off the top.
    var body: some View {
        Color.clear
            .ignoresSafeArea(edges: .top)
            .overlay(alignment: .top) { wash }
            .allowsHitTesting(false)
            .accessibilityHidden(true)
    }

    @ViewBuilder private var wash: some View {
        let top = tint.map { Color(rgb: $0.headerTop) } ?? .clear
        let deep = tint.map { Color(rgb: $0.deep) } ?? .clear
        // The shared page backdrop draws the title ground (the colour, running out into the page); the colour is the core's
        // cover mood, or the cover's two tones until the mesh is there.
        SwiftlyPageBackdrop(.movie, since: Self.since) {
            if let cover {
                // The cover's two tones lie under the mood mesh: the core knows them on the first frame, the mesh
                // needs the big picture first and cross-fades in over them, never in from the bare page.
                ZStack(alignment: .top) {
                    if tint != nil { twoTones(top: top, deep: deep) }
                    MoodReason(url: cover, since: Self.since)
                }
            } else {
                twoTones(top: top, deep: deep)
            }
        }
        .frame(maxWidth: .infinity)
        .ignoresSafeArea(edges: .top)
        .opacity(tint == nil && cover == nil ? 0 : 1)
        .animation(SwiftlyMotion.animation(.backdrop, reduceMotion: Theme.motionReduced), value: tint == nil)
        .allowsHitTesting(false)
        .accessibilityHidden(true)
    }

    private func twoTones(top: Color, deep: Color) -> some View {
        ZStack {
            // More cover colour: the two tones of the cover, eased stops (no band where the slope changes).
            LinearGradient(stops: [
                .init(color: top, location: 0),
                .init(color: top.mix(with: deep, by: 0.5), location: 0.32),   // token-lint: allow draft wash stop
                .init(color: deep.opacity(0.86), location: 0.58),             // token-lint: allow draft wash stop
                .init(color: deep.opacity(0.36), location: 0.8),              // token-lint: allow draft wash stop
                .init(color: deep.opacity(0), location: 1),
            ], startPoint: .top, endPoint: .bottom)
        }
        .frame(height: 720)   // token-lint: allow draft wash height
    }
}

/// Loading: the head's shape (cover, title, button), quiet.
struct AlbumPlaceholder: View {
    var body: some View {
        VStack(spacing: AlbumMetric.headGap) {
            SwiftlySkeleton(corner: AlbumMetric.coverCorner, fill: Theme.area)
                .frame(width: AlbumMetric.cover, height: AlbumMetric.cover)
            SwiftlySkeleton(corner: Theme.cornerSmall, fill: Theme.area)
                .frame(width: 200, height: 24)   // token-lint: allow placeholder title
            SwiftlySkeleton(corner: SwiftlyTokens.Radius.button, fill: Theme.area)
                .frame(height: SwiftlyTokens.Size.primaryHeight)
                .padding(.horizontal, Theme.edgeSpacing)
        }
        .padding(.top, AlbumMetric.headTop)
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(Text("Lädt"))
    }
}

extension View {
    /// The edge of a centred cover (white 8 %).
    func pageCoverFinish(corner: CGFloat = Theme.cornerTile) -> some View {
        overlay {
            RoundedRectangle(cornerRadius: corner, style: .continuous)
                .strokeBorder(Color.white.opacity(0.08), lineWidth: CGFloat(SwiftlyDesignTokens.Touch.musicCoverEdgeWidth))   // token-lint: allow cover edge #FFFFFF14
        }
        .accessibilityHidden(true)
    }
}
