import SwiftUI
import JellyfinKit
import SwiftlyDesign

/// **A page's ground out of its own cover**: the big player's ground (`CoverWash`, the same maths), drawn soft behind the head
/// and running out into the dark. Made from exactly the pictures the sleeve shows, one cover or a mosaic's four, so picture and
/// colour never come from two sources. No cover: nothing, the page stays black. The page gives the size it covers.
struct CoverPageGround: View {
    /// How dark it gets on the way down, as shares of the height.
    typealias Run = [(at: CGFloat, dark: Double)]
    /// The iPhone's album page (template: "Auslauf" over 640 points).
    static let album: Run = [(0, 0.10), (0.35, 0.25), (0.75, 0.82), (1, 1)]   // token-lint: allow template iPhone Album neu
    static let albumHeight: CGFloat = 640                                     // token-lint: allow template iPhone Album neu

    /// One address, or the four of a mosaic in their order.
    let covers: [URL]
    /// The other sizes of each cover: the one the touched tile left in memory gives the ground before the page's own size is there.
    var near: [[URL]] = []
    /// The height the colour runs over; below it the page's own ground shows.
    let height: CGFloat
    /// The height the picture is spread over (the whole screen); only its upper `height` is seen.
    let spread: CGFloat
    var run: Run = Self.album

    private struct Ask: Equatable { let covers: [URL]; let tries: Int }
    @State private var tries = 0
    /// The covers failed for a reason that can pass: once more when the server is back, as `PictureTask` does for the sleeve.
    @State private var miss = PictureMiss()
    @State private var drawn: (covers: [URL], ground: CGImage)?

    var body: some View {
        // A ground made before stands in the first frame.
        let ground = CoverPageGrounds.shared.known(covers) ?? drawn.flatMap { $0.covers == covers ? $0.ground : nil }
        Color.clear
            .overlay(alignment: .top) {
                if let ground {
                    Image(decorative: ground, scale: 1).resizable().interpolation(.high)
                        .frame(height: spread)
                        .transition(.opacity)
                }
            }
            .overlay {
                if ground != nil {
                    LinearGradient(stops: run.map { .init(color: Theme.reason.opacity($0.dark), location: $0.at) }, startPoint: .top, endPoint: .bottom)
                        .transition(.opacity)
                }
            }
            .frame(height: height, alignment: .top)
            .clipped()
            .allowsHitTesting(false)
            .accessibilityHidden(true)
            .task(id: Ask(covers: covers, tries: tries)) {
                if miss != PictureMiss() { miss = PictureMiss() }
                guard CoverPageGrounds.shared.known(covers) == nil else { return }
                let round = ServerReturn.shared.round
                let made = await CoverPageGrounds.shared.make(covers, near: near)
                guard !Task.isCancelled else { return }
                if let made {
                    withAnimation(Theme.reveal) { drawn = (covers, made) }
                } else if covers.contains(where: ImageCache.shared.mayComeBack) {
                    miss = PictureMiss(in: round)
                }
            }
            .onChange(of: miss.isDue(ServerReturn.shared.round)) { _, due in if due { tries += 1 } }
    }
}

/// The grounds of the pages seen last.
@MainActor
final class CoverPageGrounds {
    static let shared = CoverPageGrounds()
    private var grounds = RecentlyUsed<[URL], CGImage>(capacity: 24)

    func known(_ covers: [URL]) -> CGImage? { covers.isEmpty ? nil : grounds.peek(covers) }

    /// Loads the covers through the app's picture memory and makes their ground off the main thread. `near`: the other sizes of
    /// each cover. One that is in memory (the tile just touched) gives the same ground at once: the maths reads 64 pixels.
    func make(_ covers: [URL], near: [[URL]] = []) async -> CGImage? {
        guard !covers.isEmpty else { return nil }
        var pictures: [CGImage] = []
        for (index, url) in covers.enumerated() {
            let sizes = [url] + (near.indices.contains(index) ? near[index] : [])
            if let picture = sizes.lazy.compactMap({ ImageCache.shared.cachedCGImage($0) }).first { pictures.append(picture); continue }
            guard let picture = await ImageCache.shared.loadCGImage(url) else { return nil }
            pictures.append(picture)
        }
        let made = await Task.detached(priority: .userInitiated) { [pictures] in
            (pictures.count == 4 ? Self.mosaic(pictures) : pictures[0]).flatMap(CoverWash.bake)
        }.value
        if let made { grounds.set(made, for: covers) }
        return made
    }

    /// The four covers as one picture, row by row. The maths reads 64 pixels, so a small one is enough.
    nonisolated static func mosaic(_ pictures: [CGImage]) -> CGImage? {
        let cell = 128, side = cell * 2
        guard pictures.count == 4, let space = CGColorSpace(name: CGColorSpace.sRGB),
              let context = CGContext(data: nil, width: side, height: side, bitsPerComponent: 8, bytesPerRow: 0, space: space,
                                      bitmapInfo: CGImageAlphaInfo.noneSkipLast.rawValue) else { return nil }
        context.interpolationQuality = .high
        for (index, picture) in pictures.enumerated() {
            let place = CGRect(x: index % 2 * cell, y: (1 - index / 2) * cell, width: cell, height: cell)
            // Filled and cut like the cell on the page.
            let scale = max(CGFloat(cell) / CGFloat(picture.width), CGFloat(cell) / CGFloat(picture.height))
            let size = CGSize(width: CGFloat(picture.width) * scale, height: CGFloat(picture.height) * scale)
            context.saveGState()
            context.clip(to: place)
            context.draw(picture, in: CGRect(x: place.midX - size.width / 2, y: place.midY - size.height / 2, width: size.width, height: size.height))
            context.restoreGState()
        }
        return context.makeImage()
    }
}
