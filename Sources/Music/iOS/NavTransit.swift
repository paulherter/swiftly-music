import SwiftUI
import UIKit

/// **The way back, as UIKit runs it.** SwiftUI empties a place's path only when the pop has completely finished; after a swipe
/// the zoom still flies for a while. The page that comes back knows from the first frame, so a tap in that time opens its page
/// at once: UIKit ends the flight and starts the new one. (Until 27.12. the tap waited for the end of the flight, which on a
/// phone took more than a second.)
@MainActor final class NavTransit {
    static let shared = NavTransit()

    /// The page that is coming back: how many pages lie under and including it (0: the place's root).
    private struct Back { let place: Region; let depth: Int; let token: UUID }
    private var back: Back?

    /// Opens `route` over the page in front, also while that page is still coming back.
    func open(_ route: MusicRoute, on path: Binding<[MusicRoute]>) {
        var next = path.wrappedValue
        if let back, next.count > back.depth { next.removeLast(next.count - back.depth) }
        next.append(route)
        path.wrappedValue = next
    }

    fileprivate func begins(_ place: Region, depth: Int) -> UUID {
        let new = Back(place: place, depth: depth, token: UUID())
        back = new
        return new.token
    }

    fileprivate func ended(_ token: UUID) {
        guard back?.token == token else { return }
        back = nil
    }
}

/// Behind every page of a place's stack: reports its way back into view to `NavTransit`.
struct NavTransitWatch: UIViewControllerRepresentable {
    let place: Region

    func makeUIViewController(context: Context) -> UIViewController { Holder(place: place) }
    func updateUIViewController(_ vc: UIViewController, context: Context) {}

    private final class Holder: UIViewController {
        private let place: Region
        /// The first time a page comes into view it is being opened, not returned to.
        private var stood = false

        init(place: Region) {
            self.place = place
            super.init(nibName: nil, bundle: nil)
        }
        @available(*, unavailable) required init?(coder: NSCoder) { fatalError("not from a nib") }

        override func viewWillAppear(_ animated: Bool) {
            super.viewWillAppear(animated)
            defer { stood = true }
            guard stood, let coordinator = transitionCoordinator ?? parent?.transitionCoordinator,
                  let page = sequence(first: self as UIViewController, next: \.parent).first(where: { $0.parent is UINavigationController }),
                  let depth = page.navigationController?.viewControllers.firstIndex(of: page) else { return }
            let token = NavTransit.shared.begins(place, depth: depth)
            // Let go before the page was gone: it stays.
            coordinator.notifyWhenInteractionChanges { if $0.isCancelled { NavTransit.shared.ended(token) } }
            coordinator.animate(alongsideTransition: nil) { _ in NavTransit.shared.ended(token) }
        }
    }
}
