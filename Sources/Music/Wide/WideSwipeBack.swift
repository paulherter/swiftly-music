import SwiftlyDesign
import SwiftUI
import UIKit

/// **The swipe back on the iPad**, from anywhere on the page. The pages are see-through over one ground, so the system's own
/// swipe would drag one page over the other and show both. Here the page goes with the finger and fades while it moves; once
/// it is let go far enough, the page behind it fades in. Let go early, it comes back.
///
/// Put it as `.background` on every page of the wide stacks. One recognizer per navigation controller; the Mac has none.
struct WideSwipeBack: UIViewControllerRepresentable {
    let back: () -> Void

    func makeUIViewController(context: Context) -> UIViewController { Holder() }
    func updateUIViewController(_ holder: UIViewController, context: Context) { (holder as? Holder)?.back = back }

    private final class Holder: UIViewController {
        var back: () -> Void = {}

        override func loadView() {
            view = UIView()
            view.isUserInteractionEnabled = false
        }

        override func didMove(toParent parent: UIViewController?) {
            super.didMove(toParent: parent)
            install()
        }

        override func viewDidAppear(_ animated: Bool) {
            super.viewDidAppear(animated)
            install()
        }

        private func install() {
            guard !WideMetric.desktop else { return }
            WideBackPan.install(on: navigationController) { [weak self] in self?.back() }
        }
    }
}

@MainActor
private final class WideBackPan: NSObject, UIGestureRecognizerDelegate {
    private weak var navigation: UINavigationController?
    private var back: () -> Void = {}
    private let pan = UIPanGestureRecognizer()
    /// The page under the finger.
    private weak var page: UIView?
    nonisolated(unsafe) private static var key: UInt8 = 0

    static func install(on navigation: UINavigationController?, back: @escaping () -> Void) {
        guard let navigation else { return }
        let one: WideBackPan
        if let have = objc_getAssociatedObject(navigation, &key) as? WideBackPan {
            one = have
        } else {
            one = WideBackPan()
            one.navigation = navigation
            one.pan.delegate = one
            one.pan.maximumNumberOfTouches = 1
            one.pan.addTarget(one, action: #selector(moved))
            navigation.view.addGestureRecognizer(one.pan)
            objc_setAssociatedObject(navigation, &key, one, .OBJC_ASSOCIATION_RETAIN_NONATOMIC)
        }
        one.back = back
        one.restSystem()
    }

    private func restSystem() {
        navigation?.interactivePopGestureRecognizer?.isEnabled = false
        if #available(iOS 26.0, *) { navigation?.interactiveContentPopGestureRecognizer?.isEnabled = false }
    }

    @objc private func moved() {
        guard let navigation else { return }
        switch pan.state {
        case .began:
            page = navigation.topViewController?.viewIfLoaded
            page?.layer.removeAllAnimations()
        case .changed:
            follow(max(pan.translation(in: nil).x, 0))
        case .ended:
            let way = max(pan.translation(in: nil).x, 0), speed = pan.velocity(in: nil).x
            // Where the finger would come to rest decides, as with the system's own way back.
            let width = navigation.view.bounds.width
            if way + speed * 0.3 > width * 0.3 { leave() } else { stay() }   // token-lint: allow share of the page
        case .cancelled, .failed:
            stay()
        default: break
        }
    }

    /// With the finger; it fades over the whole width, so there is always a page to see while the finger holds it.
    private func follow(_ x: CGFloat) {
        guard let page else { return }
        page.transform = CGAffineTransform(translationX: x, y: 0)
        page.alpha = 1 - min(x / max(page.bounds.width, 1), 1)
    }

    private func stay() {
        guard let page else { return }
        self.page = nil
        UIView.animate(withDuration: SwiftlyTokens.Motion.standard.response, delay: 0, options: [.curveEaseOut, .allowUserInteraction]) {
            page.transform = .identity
            page.alpha = 1
        }
    }

    private func leave() {
        guard let page else { return }
        self.page = nil
        let end = page.transform.tx + WideMetric.margin
        UIView.animate(withDuration: SwiftlyLook.Motion.page.response, delay: 0, options: .curveEaseOut) {
            page.transform = CGAffineTransform(translationX: end, y: 0)
            page.alpha = 0
        }
        // Asked for at once: the stack needs a few frames for it, and what is left of this page fades meanwhile. The page behind
        // begins as soon as it stands, over the last of this one.
        back()
        // Should the page still be wanted (the way back was not taken), it must not stay invisible.
        DispatchQueue.main.asyncAfter(deadline: .now() + 0.5) { [weak self] in
            guard self?.page !== page else { return }
            page.transform = .identity
            page.alpha = 1
        }
    }

    func gestureRecognizerShouldBegin(_ recognizer: UIGestureRecognizer) -> Bool {
        guard let navigation, navigation.viewControllers.count > 1, navigation.transitionCoordinator == nil, page == nil else { return false }
        let speed = pan.velocity(in: nil)
        guard speed.x > 0, speed.x > abs(speed.y) else { return false }
        // A row that is scrolled goes back to its beginning first.
        var view = navigation.view.hitTest(pan.location(in: navigation.view), with: nil)
        while let here = view, here !== navigation.view {
            if let row = here as? UIScrollView, row.contentSize.width > row.bounds.width + 1,
               row.contentOffset.x > -row.adjustedContentInset.left + 1 { return false }
            view = here.superview
        }
        return true
    }

    func gestureRecognizer(_ recognizer: UIGestureRecognizer, shouldBeRequiredToFailBy other: UIGestureRecognizer) -> Bool {
        other.view is UIScrollView
    }
}
