import GameController
import JellyfinKit
import SwiftUI

// The Siri Remote's surface and click ring without the film player, so Swiftly Music's time bar is moved the same way.

/// The remote's swipe surface.
///
/// **Why UIKit.** SwiftUI reports only `onMoveCommand` from the trackpad: one step per swipe, without distance or speed. Seeking needs the finger movement itself, which tvOS releases only through a `UIPanGestureRecognizer` with indirect touches.
///
/// **Why on the window.** Indirect touches have no location on the picture; tvOS delivers them to the focused view and lets them travel up the chain. A layer in the ZStack is a sibling of the bar, not its ancestor, so nothing would ever arrive there. The window is the only point where both meet. The player fills it entirely, and `dismantleUIView` removes the recognizer on teardown.
struct SwipeField: UIViewRepresentable {
    let begins: () -> Void
    /// Distance since the last call and the speed, both in points.
    let moved: (CGFloat, CGFloat) -> Void
    let ends: (CGFloat) -> Void

    func makeUIView(context: Context) -> Carrier {
        let carrier = Carrier()
        carrier.isUserInteractionEnabled = false
        let recognizer = UIPanGestureRecognizer(
            target: context.coordinator,
            action: #selector(Reporter.swiped(_:)))
        recognizer.allowedTouchTypes = [NSNumber(value: UITouch.TouchType.indirect.rawValue)]
        // Focus must keep moving: the same swipe moves it too, and a recognizer that swallows the touch cripples the controls.
        recognizer.cancelsTouchesInView = false
        recognizer.delaysTouchesBegan = false
        recognizer.delegate = context.coordinator
        carrier.recognizer = recognizer
        return carrier
    }

    func updateUIView(_ carrier: Carrier, context: Context) {
        context.coordinator.parent = self
    }

    static func dismantleUIView(_ carrier: Carrier, coordinator: Reporter) {
        guard let recognizer = carrier.recognizer else { return }
        recognizer.view?.removeGestureRecognizer(recognizer)
    }

    func makeCoordinator() -> Reporter { Reporter(self) }

    /// Attaches the recognizer to the window as soon as there is one.
    final class Carrier: UIView {
        var recognizer: UIPanGestureRecognizer?

        override func didMoveToWindow() {
            super.didMoveToWindow()
            guard let recognizer else { return }
            recognizer.view?.removeGestureRecognizer(recognizer)
            window?.addGestureRecognizer(recognizer)
        }
    }

    final class Reporter: NSObject, UIGestureRecognizerDelegate {
        var parent: SwipeField
        private var last: CGFloat = 0
        /// Only a clearly horizontal swipe is seeking.
        private var active = false

        init(_ parent: SwipeField) { self.parent = parent }

        /// **Only horizontal seeks.** Before, any touch sufficed: whoever swiped up to reach "Next episode" or settings got the scrub marker. Now seeking starts only after 40 points that go at least twice as far sideways as up or down. Everything else is left to focus.
        @objc func swiped(_ recognizer: UIPanGestureRecognizer) {
            let t = recognizer.translation(in: nil)
            switch recognizer.state {
            case .began:
                active = false
                last = 0
            case .changed:
                if !active {
                    guard abs(t.x) > 40, abs(t.x) > abs(t.y) * 2 else { return }
                    active = true
                    last = t.x
                    parent.begins()
                    return
                }
                let distance = t.x - last
                last = t.x
                parent.moved(distance, recognizer.velocity(in: nil).x)
            case .ended:
                if active { parent.ends(recognizer.velocity(in: nil).x) }
                active = false
            case .cancelled, .failed:
                if active { parent.ends(0) }
                active = false
            default:
                break
            }
        }

        // Alongside the focus system, not instead of it.
        func gestureRecognizer(_ recognizer: UIGestureRecognizer,
                               shouldRecognizeSimultaneouslyWith other: UIGestureRecognizer) -> Bool {
            true
        }
    }
}

/// Reads the Siri Remote's click ring directly, on press **and** release.
///
/// SwiftUI's `onMoveCommand` reports single steps only; whether someone is holding it does not learn. GameController delivers the press with its location on the surface: far left, far right, or middle (which stays with focus).
@MainActor
final class ClickRing {
    private var begins: ((Int) -> Void)?
    /// Called on release with the edge of a first-generation remote's press.
    private var ends: ((Int?) -> Void)?
    /// The middle of the ring pressed and released (hold for 2x); the edges above are unaffected.
    private var middleBegins: (() -> Void)?
    private var middleEnds: (() -> Void)?
    private var observer: NSObjectProtocol?
    private var held = false
    private var middleHeld = false
    /// **The edge of the last press on a first-generation Siri Remote.**
    ///
    /// Its surface is one button, so the click also arrives as the middle button on the focused view; the view's tap handler asks `takeTap` whether it was an edge and stays out of the way.
    private var edgeClick = EdgeClick()
    /// The edge under the finger right now: -1 left, 1 right, `nil` in the middle or on any other remote.
    var heldEdge: Int? { edgeClick.held }
    /// Whether the tap that just arrived is the second report of an edge press.
    func takeTap() -> Bool { edgeClick.takeTap(at: Date()) }

    func observe(begins: @escaping (Int) -> Void, ends: @escaping (Int?) -> Void,
                 middleBegins: (() -> Void)? = nil, middleEnds: (() -> Void)? = nil) {
        self.begins = begins
        self.ends = ends
        self.middleBegins = middleBegins
        self.middleEnds = middleEnds
        allSetUp()
        observer = NotificationCenter.default.addObserver(
            forName: .GCControllerDidConnect, object: nil, queue: .main
        ) { [weak self] _ in
            // Do not pass the device from the notification; that crosses the actor boundary. Just set all up again; it is cheap and idempotent.
            MainActor.assumeIsolated { self?.allSetUp() }
        }
    }

    func resolve() {
        if let observer { NotificationCenter.default.removeObserver(observer) }
        observer = nil
        for c in GCController.controllers() {
            c.microGamepad?.buttonA.pressedChangedHandler = nil
            c.microGamepad?.reportsAbsoluteDpadValues = false
        }
        begins = nil
        ends = nil
        middleBegins = nil
        middleEnds = nil
        middleHeld = false
        edgeClick = EdgeClick()
    }

    private func allSetUp() {
        GCController.controllers().forEach(setUp)
    }

    private func setUp(_ c: GCController) {
        guard let pad = c.microGamepad else { return }
        pad.reportsAbsoluteDpadValues = true
        // Only the first remote has no ring; the later ones and the Control Center remote send edges as direction presses.
        let firstGeneration = c.productCategory == GCProductCategorySiriRemote1stGen
        AppLog.writeOut("[Spulen] Fernbedienung: \(c.productCategory)")
        // **Right here, not one turn later.** GameController calls on its `handlerQueue`, which is the main queue, the same guarantee as for the observer above. `DispatchQueue.main.async` pushed every press back by a turn and bypassed the check on which actor it arrives.
        pad.buttonA.pressedChangedHandler = { [weak self, weak pad] _, _, pressed in
            MainActor.assumeIsolated {
                let x = pad?.dpad.xAxis.value ?? 0
                self?.pressed(x: x, an: pressed, firstGeneration: firstGeneration)
            }
        }
    }

    private func pressed(x: Float, an: Bool, firstGeneration: Bool) {
        if an {
            let bearing = abs(x) > 0.5 ? (x < 0 ? -1 : 1) : nil
            edgeClick.pressed(firstGeneration ? bearing : nil)
            guard let bearing else {
                middleHeld = true
                middleBegins?()
                return
            }
            held = true
            begins?(bearing)
        } else {
            let edge = edgeClick.released(at: Date())
            if held {
                held = false
                ends?(edge)
            }
            if middleHeld {
                middleHeld = false
                middleEnds?()
            }
        }
    }
}
