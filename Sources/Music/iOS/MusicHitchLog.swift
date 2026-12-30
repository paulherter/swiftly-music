#if DEBUG || SWIFTLY_PROBE
import QuartzCore
import UIKit
import ObjectiveC

/// `-MusicHitchLog`: DEBUG-only frame-lateness log for the hitch UI tests. XCTHitchMetric records nothing in the Simulator,
/// so every display-link tick is appended to `ticks.csv` as `<unix time>,<late ms>,<frame ms>` (late = 0 when on time).
/// The folder comes from `-MusicHitchDir` (the UI test's own tmp folder, so the test can read it); the file is cleared at every launch.
/// `MusicUITests/SmoothHitchTests` writes its window marks to `marks.txt` in the same folder and counts long frames per window.
@MainActor
final class MusicHitchLog: NSObject {
    static let shared = MusicHitchLog()
    private var last: CFTimeInterval = 0
    private var handle: FileHandle?
    private var pending = ""

    static func startIfRequested() {
        guard UserDefaults.standard.bool(forKey: "MusicHitchLog") else { return }
        shared.start()
    }

    private func start() {
        let dir = UserDefaults.standard.string(forKey: "MusicHitchDir") ?? (NSTemporaryDirectory() + "music-hitch")
        try? FileManager.default.createDirectory(atPath: dir, withIntermediateDirectories: true)
        let path = dir + "/ticks.csv"
        FileManager.default.createFile(atPath: path, contents: nil)   // clears the file: one run per file
        handle = FileHandle(forWritingAtPath: path)
        if UserDefaults.standard.bool(forKey: "LayerLog") { Self.swizzleDisplay(dir + "/layers.txt") }
        let link = CADisplayLink(target: self, selector: #selector(tick(_:)))
        link.add(to: .main, forMode: .common)
        Timer.scheduledTimer(withTimeInterval: 0.5, repeats: true) { [weak self] _ in
            MainActor.assumeIsolated {
                guard let self, !self.pending.isEmpty else { return }
                self.handle?.write(Data(self.pending.utf8))
                self.pending = ""
            }
        }
    }

    /// `-LayerLog 1`: names every layer whose CPU `_display` took over 4 ms (class, size, delegate, owner view chain).
    private static func swizzleDisplay(_ path: String) {
        FileManager.default.createFile(atPath: path, contents: nil)
        let sel = NSSelectorFromString("_display")
        guard let m = class_getInstanceMethod(CALayer.self, sel) else { return }
        typealias Fn = @convention(c) (AnyObject, Selector) -> Void
        let orig = unsafeBitCast(method_getImplementation(m), to: Fn.self)
        let block: @convention(block) (AnyObject) -> Void = { layer in
            let t0 = CACurrentMediaTime()
            orig(layer, sel)
            let ms = (CACurrentMediaTime() - t0) * 1000
            guard ms > 1.5, let l = layer as? CALayer else { return }
            var chain: [String] = []
            var cur: CALayer? = l
            while let c = cur, chain.count < 8 { chain.append((c.delegate.map { String(describing: type(of: $0)) } ?? String(describing: type(of: c))).prefix(60) + "\(Int(c.bounds.width))x\(Int(c.bounds.height))"); cur = c.superlayer }
            let desc = l.delegate.map { String(describing: $0).prefix(160) } ?? ""
            let line = String(format: "%.4f %.1fms ", Date().timeIntervalSince1970, ms) + "[\(desc)] pos=\(Int(l.position.x)),\(Int(l.position.y)) " + chain.prefix(3).joined(separator: " < ") + "\n"
            if let h = FileHandle(forWritingAtPath: path) { h.seekToEndOfFile(); h.write(Data(line.utf8)); try? h.close() }
        }
        method_setImplementation(m, imp_implementationWithBlock(block))
        swizzleNeedsDisplay(path)
    }

    /// `-LayerLog 1`: backtrace of the first 12 `setNeedsDisplay` calls on a full-screen layer (who invalidates the root layer).
    private static var needsDisplayCount = 0
    private static func swizzleNeedsDisplay(_ path: String) {
        for name in ["setNeedsDisplay", "setNeedsDisplayInRect:"] {
            let sel = NSSelectorFromString(name)
            guard let m = class_getInstanceMethod(CALayer.self, sel) else { continue }
            let orig = method_getImplementation(m)
            let block: @convention(block) (AnyObject, CGRect) -> Void = { layer, rect in
                if let l = layer as? CALayer, l.bounds.width >= 400, l.bounds.height >= 870, needsDisplayCount < 12 {
                    needsDisplayCount += 1
                    let text = "NEEDSDISPLAY \(name) \(l.delegate.map { String(describing: type(of: $0)) } ?? "-")\n" + Thread.callStackSymbols.prefix(25).joined(separator: "\n") + "\n\n"
                    if let h = FileHandle(forWritingAtPath: path) { h.seekToEndOfFile(); h.write(Data(text.utf8)); try? h.close() }
                }
                if name == "setNeedsDisplay" {
                    unsafeBitCast(orig, to: (@convention(c) (AnyObject, Selector) -> Void).self)(layer, sel)
                } else {
                    unsafeBitCast(orig, to: (@convention(c) (AnyObject, Selector, CGRect) -> Void).self)(layer, sel, rect)
                }
            }
            method_setImplementation(m, imp_implementationWithBlock(block))
        }
    }

    /// A window mark for a run without XCTest (`SheetScript` `-SheetPanes hitch`): same file and format as the UI tests' marks.
    static func mark(_ what: String) {
        let dir = UserDefaults.standard.string(forKey: "MusicHitchDir") ?? (NSTemporaryDirectory() + "music-hitch")
        let path = dir + "/marks.txt"
        if !FileManager.default.fileExists(atPath: path) { FileManager.default.createFile(atPath: path, contents: nil) }
        guard let h = FileHandle(forWritingAtPath: path) else { return }
        h.seekToEndOfFile()
        h.write(Data(String(format: "%.4f %@\n", Date().timeIntervalSince1970, what).utf8))
        try? h.close()
    }

    @objc private func tick(_ link: CADisplayLink) {
        defer { last = link.timestamp }
        guard last > 0 else { return }
        let expected = link.targetTimestamp - link.timestamp
        let dt = link.timestamp - last
        guard expected > 0 else { return }
        let late = dt > expected * 1.5 ? (dt - expected) * 1000 : 0
        pending += String(format: "%.4f,%.2f,%.2f\n", Date().timeIntervalSince1970, late, dt * 1000)
        if pending.count > 4000 {
            handle?.write(Data(pending.utf8))
            pending = ""
        }
    }
}
#endif
