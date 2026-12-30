import SwiftlyDesign
import SwiftUI
import UIKit

/// **The tone of a cover for the mini player** (the core's `cover_tint`, A5 feeds it). The big player takes its colours
/// from the cover itself (`CoverWash`).
struct SheetTints: Equatable, Sendable {
    var mini: SheetRGB

    static func derived(fromMini mini: SheetRGB) -> SheetTints { SheetTints(mini: mini) }
}

/// **The player's ground per cover** (`CoverGround`, the maths): made once per song off the main thread, never in a
/// `body`, kept small and only drawn larger.
enum CoverWash {
    /// The entry keeps its cover alive: an identifier of a freed image could be reused by a new cover and hand it the
    /// old ground. A hit counts only when the very same object is still there (`===`).
    private struct Entry { let cover: UIImage; let wash: UIImage }
    nonisolated(unsafe) private static var cache: [ObjectIdentifier: Entry] = [:]
    private static let lock = NSLock()

    /// Makes the ground of a cover ahead of its song change on the main thread (DEBUG stand-in only; the player model
    /// uses `prepare`, which works off the main thread).
    @MainActor static func prewarm(_ cover: UIImage?) { if let cover { store(cover, make(cover)) } }

    /// The ground if it is ready, never computed here: the sheet's `body` must not grade a picture.
    nonisolated static func cached(for cover: UIImage?) -> UIImage? {
        guard let cover else { return nil }
        lock.lock(); defer { lock.unlock() }
        guard let entry = cache[ObjectIdentifier(cover)], entry.cover === cover else { return nil }
        return entry.wash
    }

    /// Makes the ground off the main thread; the caller tells the sheet (`NowPlayingSource.washRevision`) when it is there.
    static func prepare(_ cover: UIImage?) async {
        guard let cover, cached(for: cover) == nil else { return }
        let box = WashBox(image: cover)
        let made = await Task.detached(priority: .utility) { WashBox(image: make(box.image)) }.value
        store(cover, made.image)
    }

    private struct WashBox: @unchecked Sendable { let image: UIImage? }

    nonisolated static func store(_ cover: UIImage, _ wash: UIImage?) {
        guard let wash else { return }
        lock.lock(); defer { lock.unlock() }
        if cache.count > 16 { cache.removeAll() }
        cache[ObjectIdentifier(cover)] = Entry(cover: cover, wash: wash)
    }

    nonisolated private static func make(_ cover: UIImage?) -> UIImage? {
        cover?.cgImage.flatMap(bake).map { UIImage(cgImage: $0) }
    }

    /// Larger covers are drawn down to this side first; the maths reads 64 pixels anyway.
    nonisolated private static let largest = 1206
    /// How much larger than the 64 pixel result the kept picture is: enough that the last scaling shows no grid.
    nonisolated private static let factor = 4

    /// The cover's ground as a picture: 16 bits per channel, so the long soft ramps have no steps when drawn full screen.
    nonisolated static func bake(_ cover: CGImage) -> CGImage? {
        let shrink = min(1, Double(largest) / Double(max(cover.width, cover.height, 1)))
        let width = max(Int((Double(cover.width) * shrink).rounded()), 1), height = max(Int((Double(cover.height) * shrink).rounded()), 1)
        guard let space = CGColorSpace(name: CGColorSpace.sRGB) else { return nil }
        var bytes = [UInt8](repeating: 0, count: width * height * 4)
        let drawn = bytes.withUnsafeMutableBytes { raw -> Bool in
            guard let context = CGContext(data: raw.baseAddress, width: width, height: height, bitsPerComponent: 8, bytesPerRow: width * 4,
                                          space: space, bitmapInfo: CGImageAlphaInfo.noneSkipLast.rawValue) else { return false }
            context.interpolationQuality = .high
            context.draw(cover, in: CGRect(x: 0, y: 0, width: width, height: height))
            return true
        }
        guard drawn else { return nil }
        let ground = CoverGround.enlarged(CoverGround.paint(CoverGround.copy(bytes, width: width, height: height)), factor: factor)
        var words = [UInt16](repeating: .max, count: ground.width * ground.height * 4)
        for i in 0 ..< ground.width * ground.height {
            for c in 0 ..< 3 { words[i * 4 + c] = UInt16((min(max(ground.pixels[i * 3 + c], 0), 1) * 65_535).rounded()) }
        }
        let data = words.withUnsafeBytes { Data($0) }
        guard let provider = CGDataProvider(data: data as CFData) else { return nil }
        return CGImage(width: ground.width, height: ground.height, bitsPerComponent: 16, bitsPerPixel: 64, bytesPerRow: ground.width * 8,
                       space: space, bitmapInfo: CGBitmapInfo(rawValue: CGImageAlphaInfo.noneSkipLast.rawValue | CGBitmapInfo.byteOrder16Little.rawValue),
                       provider: provider, decode: nil, shouldInterpolate: true, intent: .defaultIntent)
    }
}

/// **The player's ground on screen**: the finished picture scaled up, or the quiet grey run of a song without a cover.
struct CoverGroundView: View {
    let wash: UIImage?

    private static let top = SheetRGB(token: 0x3A3A40FF)      // token-lint: allow ground of a song without a cover (template)
    private static let bottom = SheetRGB(token: 0x121214FF)   // token-lint: allow ground of a song without a cover (template)

    var body: some View {
        if let wash {
            Image(uiImage: wash).resizable().interpolation(.high)
        } else {
            LinearGradient(colors: [Self.top.color, Self.bottom.color], startPoint: .top, endPoint: .bottom)
        }
    }
}

#if !os(tvOS)
// MARK: - The open card edge to edge

extension SheetGeometry {
    /// The whole open player: from the screen's top edge (under the status bar) to the bottom.
    var openCardSize: CGSize { CGSize(width: full.width, height: full.maxY) }
}
#endif
