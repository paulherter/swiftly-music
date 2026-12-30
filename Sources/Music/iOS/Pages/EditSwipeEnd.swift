import SwiftUI
import UIKit

/// **While a page is being edited, the swipe to the right ends the editing**, as its back button does, instead of leaving the
/// page. Put it as `.background` on the edit page. One recognizer on the page's own view; the system's own swipes back are
/// switched off as long as the edit page stands. Waiting for ours was not enough for them: a very quick swipe from the edge
/// still closed the page (25.12.), and the rule of the zoom was not asked for it.
struct EditSwipeEnd: UIViewControllerRepresentable {
    let end: () -> Void

    func makeUIViewController(context: Context) -> Holder { Holder() }
    func updateUIViewController(_ holder: Holder, context: Context) { holder.end = end }
    static func dismantleUIViewController(_ holder: Holder, coordinator: ()) { holder.remove() }

    final class Holder: UIViewController, UIGestureRecognizerDelegate {
        var end: () -> Void = {}
        private var resting: [UIGestureRecognizer] = []
        private lazy var pan: UIPanGestureRecognizer = {
            let pan = UIPanGestureRecognizer(target: self, action: #selector(moved))
            pan.delegate = self
            pan.maximumNumberOfTouches = 1
            return pan
        }()

        override func loadView() {
            view = UIView()
            view.isUserInteractionEnabled = false
        }

        // The edit page comes into a page that stands already, so its appearing alone is not a safe moment.
        override func didMove(toParent parent: UIViewController?) {
            super.didMove(toParent: parent)
            if parent != nil { attach() }
        }

        override func viewDidAppear(_ animated: Bool) {
            super.viewDidAppear(animated)
            attach()
        }

        /// On the pushed page itself: the outermost controller under the navigation.
        private func attach() {
            guard pan.view == nil, let navigation = navigationController else { return }
            var page: UIViewController = self
            while let next = page.parent, !(next is UINavigationController) { page = next }
            rest(from: page.view, navigation)
            page.view.addGestureRecognizer(pan)
        }

        private func rest(from page: UIView, _ navigation: UINavigationController) {
            var back = [navigation.interactivePopGestureRecognizer]
            if #available(iOS 26.0, *) { back.append(navigation.interactiveContentPopGestureRecognizer) }
            var view: UIView? = page
            while let here = view, !(here is UIWindow) {
                for one in here.gestureRecognizers ?? [] {
                    #if DEBUG
                    NSLog("edit swipe: %@ on %@ enabled=%d", String(describing: type(of: one)), String(describing: type(of: here)), one.isEnabled ? 1 : 0)
                    #endif
                    if one is UIScreenEdgePanGestureRecognizer { back.append(one) }
                }
                view = here.superview
            }
            resting = back.compactMap { $0 }.filter(\.isEnabled)
            resting.forEach { $0.isEnabled = false }
        }

        func remove() {
            pan.view?.removeGestureRecognizer(pan)
            resting.forEach { $0.isEnabled = true }
            resting = []
        }

        @objc private func moved() {
            guard pan.state == .ended else { return }
            let way = pan.translation(in: nil).x, speed = pan.velocity(in: nil).x
            // Where the finger would come to rest decides, as with the system's own way back.
            if way + speed * 0.1 > 100 { end() }   // token-lint: allow distance of the swipe
        }

        func gestureRecognizerShouldBegin(_ recognizer: UIGestureRecognizer) -> Bool {
            let speed = pan.velocity(in: nil)
            return speed.x > 0 && speed.x > abs(speed.y)
        }

        func gestureRecognizer(_ recognizer: UIGestureRecognizer, shouldBeRequiredToFailBy other: UIGestureRecognizer) -> Bool {
            other is UIPanGestureRecognizer
        }
    }
}
