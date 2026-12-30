#if DEBUG || SWIFTLY_PROBE
import QuartzCore
import UIKit

/// **Which refresh rate the app asks for, and what the flight costs the render server** (measuring builds only).
///
/// The simulator never shows more than 60 frames a second, but the requests are the same code as on a phone: a ProMotion
/// display runs a display link without a range at 60, and higher only for a link or animation that asks for it. So the probe
/// logs every range a `CADisplayLink` or a `CAAnimation` gets, with its owner, next to the scenario that ran.
///
/// Lines: `rate link target=<class> min=… max=… preferred=…`, `rate anim key=<key path> …`, `layers …` (one per census).
@MainActor
enum FrameRateProbe {
    private static var installed = false

    static func install() {
        guard !installed else { return }
        installed = true
        ranges()
        updateLinks()
        owners()
        animations()
    }

    private typealias SetRange = @convention(c) (AnyObject, Selector, CAFrameRateRange) -> Void
    private typealias AddLink = @convention(c) (AnyObject, Selector, RunLoop, RunLoop.Mode) -> Void
    private typealias AddAnimation = @convention(c) (CALayer, Selector, CAAnimation, NSString?) -> Void

    private nonisolated static func text(_ r: CAFrameRateRange) -> String {
        String(format: "min=%.0f max=%.0f preferred=%.0f", r.minimum, r.maximum, r.preferred ?? 0)
    }

    private nonisolated static func ranges() {
        let name = #selector(setter: CADisplayLink.preferredFrameRateRange)
        guard let method = class_getInstanceMethod(CADisplayLink.self, name) else { return }
        let old = unsafeBitCast(method_getImplementation(method), to: SetRange.self)
        let new: @convention(block) (AnyObject, CAFrameRateRange) -> Void = { link, range in
            note("rate link id=\(id(link)) set \(text(range))")
            old(link, name, range)
        }
        method_setImplementation(method, imp_implementationWithBlock(new))
    }

    /// `UIUpdateLink` names its own range: SwiftUI and UIKit may use it instead of a display link.
    private nonisolated static func updateLinks() {
        #if !targetEnvironment(macCatalyst)
        let name = #selector(setter: UIUpdateLink.preferredFrameRateRange)
        guard let method = class_getInstanceMethod(UIUpdateLink.self, name) else { return }
        let old = unsafeBitCast(method_getImplementation(method), to: SetRange.self)
        let new: @convention(block) (AnyObject, CAFrameRateRange) -> Void = { link, range in
            note("rate update-link id=\(id(link)) set \(text(range)) from=\(caller())")
            old(link, name, range)
        }
        method_setImplementation(method, imp_implementationWithBlock(new))
        #endif
    }

    private nonisolated static func owners() {
        let name = #selector(CADisplayLink.add(to:forMode:))
        guard let method = class_getInstanceMethod(CADisplayLink.self, name) else { return }
        let old = unsafeBitCast(method_getImplementation(method), to: AddLink.self)
        let new: @convention(block) (AnyObject, RunLoop, RunLoop.Mode) -> Void = { link, loop, mode in
            let range = (link as? CADisplayLink)?.preferredFrameRateRange ?? .default
            note("rate link id=\(id(link)) added \(text(range)) from=\(caller())")
            old(link, name, loop, mode)
        }
        method_setImplementation(method, imp_implementationWithBlock(new))
    }

    private nonisolated static func animations() {
        let name = #selector(CALayer.add(_:forKey:))
        guard let method = class_getInstanceMethod(CALayer.self, name) else { return }
        let old = unsafeBitCast(method_getImplementation(method), to: AddAnimation.self)
        let new: @convention(block) (CALayer, CAAnimation, NSString?) -> Void = { layer, animation, key in
            note("rate anim key=\((animation as? CAPropertyAnimation)?.keyPath ?? "-") kind=\(type(of: animation)) \(text(animation.preferredFrameRateRange))")
            old(layer, name, animation, key)
        }
        method_setImplementation(method, imp_implementationWithBlock(new))
    }

    /// The hooks fire on any thread; the probe's file belongs to the main one.
    private nonisolated static func note(_ line: String) {
        if Thread.isMainThread { MainActor.assumeIsolated { SheetProbe.write(line) } } else { DispatchQueue.main.async { SheetProbe.write("\(line) thread=other") } }
    }

    private nonisolated static func id(_ o: AnyObject) -> String { String(UInt(bitPattern: ObjectIdentifier(o).hashValue) & 0xFFFF, radix: 16) }

    /// Who made the link: the first callers outside QuartzCore and this file's own hook.
    private nonisolated static func caller() -> String {
        Thread.callStackSymbols.dropFirst(3).prefix(6).compactMap { line in
            let parts = line.split(separator: " ", maxSplits: 3, omittingEmptySubsequences: true)
            return parts.count > 3 ? "\(parts[1])/\(parts[3].prefix(70))" : nil
        }.joined(separator: " < ")
    }

    /// Counts what the window's visible layers cost besides plain quads: live blurs, masks, shadows without a path, clips
    /// with a round corner (each an offscreen pass when it holds more than one layer) and pictures larger than their place.
    static func census(_ label: String) {
        guard let window = UIApplication.shared.connectedScenes.compactMap({ ($0 as? UIWindowScene)?.keyWindow }).first else { return }
        var n = 0, blur = 0, mask = 0, shadow = 0, clip = 0, group = 0, large: [String] = [], offscreen = 0.0, costly: [String] = []
        let screen = window.bounds
        func area(_ l: CALayer) -> Double {
            let r = l.convert(l.bounds, to: window.layer).intersection(screen)
            return r.isNull ? 0 : r.width * r.height / (screen.width * screen.height)
        }
        /// The view that owns an expensive layer, with its place: enough to find it in the code.
        func name(_ kind: String, _ l: CALayer, _ share: Double) {
            guard share > 0.03 else { return }
            offscreen += share
            var chain: [String] = [], up: CALayer? = l
            while let c = up, chain.count < 3 { if let d = c.delegate { chain.append(String(String(describing: type(of: d)).prefix(44))) }; up = c.superlayer }
            let r = l.convert(l.bounds, to: window.layer)
            costly.append(String(format: "%@ %.2f %d,%d %dx%d %@", kind, share, Int(r.minX), Int(r.minY), Int(r.width), Int(r.height), chain.joined(separator: "<")))
        }
        func walk(_ l: CALayer) {
            guard !l.isHidden, l.opacity > 0.001 else { return }
            n += 1
            let share = area(l)
            let kids = l.sublayers?.isEmpty == false
            if NSStringFromClass(type(of: l)).contains("Backdrop"), share > 0 { blur += 1; name("blur", l, share) }
            if l.mask != nil, share > 0 { mask += 1; name("mask", l, share) }
            if l.shadowOpacity > 0, l.shadowPath == nil, share > 0 { shadow += 1; name("shadow", l, share) }
            if l.masksToBounds, l.cornerRadius > 0, kids, share > 0 { clip += 1; name("clip", l, share) }
            if l.opacity < 0.999, kids, share > 0, l.allowsGroupOpacity { group += 1; name("group", l, share) }
            if let c = l.contents, CFGetTypeID(c as CFTypeRef) == CGImage.typeID, share > 0 {
                let image = c as! CGImage   // the type id was checked
                let shown = l.convert(l.bounds, to: window.layer)
                let wide = Double(image.width) / max(shown.width * window.traitCollection.displayScale, 1)
                if wide > 1.5 { large.append("\(image.width)x\(image.height)@\(Int(shown.width))") }
            }
            l.sublayers?.forEach(walk)
        }
        walk(window.layer)
        costly.forEach { SheetProbe.write("costly \(label) \($0)") }
        SheetProbe.write("layers \(label) n=\(n) blur=\(blur) mask=\(mask) shadow=\(shadow) clip=\(clip) group=\(group) offscreen=\(String(format: "%.2f", offscreen)) large=\(large.prefix(6).joined(separator: ","))")
    }
}
#endif
