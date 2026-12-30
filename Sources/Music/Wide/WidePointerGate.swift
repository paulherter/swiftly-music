import UIKit

/// **While a page scrolls, nothing under the pointer is asked** (Mac, iPad with a trackpad). UIKit asks what lies under a pointer that
/// stands still each time the page moves beneath it, and SwiftUI answers by placing the whole page anew: with the pointer on the page a scroll ran
/// at 46 frames a second instead of 88, back over tiles already built at 48 instead of 101 (27.12.), with the tiles' own answer to
/// the pointer switched off as well. An empty view on top of the window answers that one question at once. Clicks, touches and the scroll
/// itself go past it. UIKit asks with each event of the scroll and never after the last one, so the view goes while the page still rolls
/// out slowly (`WideCalm`): the tile it comes to rest on lights up. It also keeps the tiles from lighting up one after the other as they pass by.
@MainActor
final class WidePointerGate: UIView {
    private static let gates = NSMapTable<UIWindow, WidePointerGate>.weakToWeakObjects()
    /// How many scrolls hold it.
    private var holds = 0

    static func hold(_ on: Bool, in window: UIWindow?) {
        guard let window else { return }
        let gate: WidePointerGate
        if let known = gates.object(forKey: window) { gate = known } else {
            gate = WidePointerGate(frame: window.bounds)
            gate.autoresizingMask = [.flexibleWidth, .flexibleHeight]
            gate.isAccessibilityElement = false
            gate.accessibilityElementsHidden = true
            gates.setObject(gate, forKey: window)
        }
        gate.holds = max(gate.holds + (on ? 1 : -1), 0)
        if gate.holds > 0 { if gate.superview !== window { window.addSubview(gate) } } else { gate.removeFromSuperview() }
    }

    override func hitTest(_ point: CGPoint, with event: UIEvent?) -> UIView? {
        event?.type == .hover ? self : nil
    }
}
