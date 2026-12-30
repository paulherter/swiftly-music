#if DEBUG
import SwiftUI
import UIKit

/// **Where the system draws the player, frame by frame** (`-SheetProbeFile`): the drawn rectangle of the cover's own view and how
/// far the page behind is scaled. The way belongs to UIKit, so it is read from the layers it moves; a store build has none of it.
///
/// Lines: `way x=… y=… w=… h=… page=… a=…`, only while something changes.
struct PlayerWayProbe: UIViewRepresentable {
    static let on = UserDefaults.standard.string(forKey: "SheetProbeFile") != nil

    func makeUIView(context: Context) -> Probe { Probe() }
    func updateUIView(_ view: Probe, context: Context) {}

    final class Probe: UIView {
        private var ticker: LinkTicker?
        private var last = ""

        override func didMoveToWindow() {
            super.didMoveToWindow()
            ticker?.link.invalidate()
            ticker = nil
            guard window != nil else { return }
            let ticker = LinkTicker { [weak self] _ in MainActor.assumeIsolated { self?.read() } }
            ticker.link.add(to: .main, forMode: .common)
            self.ticker = ticker
        }

        private func read() {
            guard let window else { return }
            let all = flying(in: window)
            let me = shown(all.first ?? self, in: window)
            let page = window.rootViewController?.viewIfLoaded.map { shown($0, in: window).width / max($0.bounds.width, 1) } ?? 1
            var alpha: Float = 1
            var view: UIView? = self
            while let v = view { alpha *= (v.layer.presentation() ?? v.layer).opacity; view = v.superview }
            let line = String(format: "way x=%.1f y=%.1f w=%.1f h=%.1f page=%.4f a=%.3f", me.minX, me.minY, me.width, me.height, page, alpha)
            guard line != last else { return }
            last = line
            SheetProbe.write(line)
        }

        /// The view's rectangle as Core Animation draws it now: every layer on the way up at its place of this frame.
        private func shown(_ view: UIView, in window: UIWindow) -> CGRect {
            var rect = (view.layer.presentation() ?? view.layer).bounds
            var next: CALayer? = view.layer
            while let model = next, model !== window.layer {
                let layer = model.presentation() ?? model
                let anchor = CGPoint(x: layer.bounds.minX + layer.anchorPoint.x * layer.bounds.width,
                                     y: layer.bounds.minY + layer.anchorPoint.y * layer.bounds.height)
                rect = rect.applying(CGAffineTransform(translationX: -anchor.x, y: -anchor.y)
                    .concatenating(layer.affineTransform())
                    .concatenating(CGAffineTransform(translationX: layer.position.x, y: layer.position.y)))
                next = model.superlayer
            }
            return rect
        }

        /// While it flies, UIKit shows the player through a view of its own that grows from the mini player to the screen; the
        /// cover's view already stands at its end. Known by its name only; without one the cover's own view is read.
        private func flying(in view: UIView, depth: Int = 0) -> [UIView] {
            guard depth < 7 else { return [] }
            if String(describing: type(of: view)).contains("MagicMorph") { return [view] }
            return view.subviews.flatMap { flying(in: $0, depth: depth + 1) }
        }
    }
}
#endif
