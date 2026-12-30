import CoreGraphics
import Foundation
import ImageIO

/// Decodes a cover (JPEG, PNG ...) to the RGBA bytes the core's tint feeder takes (`coverSeen`).
public enum CoverPixels {
    public struct Decoded: Sendable {
        public let rgba: Data
        public let width: Int
        public let height: Int

        public init(rgba: Data, width: Int, height: Int) {
            self.rgba = rgba
            self.width = width
            self.height = height
        }
    }

    /// The picture scaled down to at most `maxEdge` pixels on the long side (the 300 tier by default),
    /// as 8-bit RGBA; `nil` when the data is no picture. Covers are opaque, so premultiplied equals straight.
    public static func decode(_ data: Data, maxEdge: Int = 300) -> Decoded? {
        guard let source = CGImageSourceCreateWithData(data as CFData, nil) else { return nil }
        let options: [CFString: Any] = [
            kCGImageSourceCreateThumbnailFromImageAlways: true,
            kCGImageSourceCreateThumbnailWithTransform: true,
            kCGImageSourceThumbnailMaxPixelSize: maxEdge,
        ]
        guard let image = CGImageSourceCreateThumbnailAtIndex(source, 0, options as CFDictionary) else { return nil }
        let width = image.width, height = image.height
        guard width > 0, height > 0 else { return nil }
        var bytes = Data(count: width * height * 4)
        let drawn = bytes.withUnsafeMutableBytes { raw -> Bool in
            guard
                let context = CGContext(
                    data: raw.baseAddress, width: width, height: height, bitsPerComponent: 8, bytesPerRow: width * 4,
                    space: CGColorSpaceCreateDeviceRGB(), bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue)
            else { return false }
            context.draw(image, in: CGRect(x: 0, y: 0, width: width, height: height))
            return true
        }
        return drawn ? Decoded(rgba: bytes, width: width, height: height) : nil
    }
}
