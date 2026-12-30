import Observation
import SwiftUI
import SwiftlyDesign
import UIKit

// How places, pages and the big player change on Apple TV, as in the Player. The remote never waits for any of it: what comes
// can be focused from its first frame, what goes takes no more focus.

/// **There or not.** The picture fades, the focus does not wait for it: a view at opacity 0 cannot take the focus, so what
/// comes begins just above it, and what goes is out of the remote's reach at once.
struct MusicTVShown: ViewModifier, Animatable {
    let shown: Bool
    var share: Double
    nonisolated var animatableData: Double {
        get { share }
        set { share = newValue }
    }

    init(_ shown: Bool) { self.init(shown, share: shown ? 1 : 0) }

    init(_ shown: Bool, share: Double) {
        self.shown = shown
        self.share = share
    }

    func body(content: Content) -> some View {
        content
            .opacity(shown ? max(share, MusicTVSpec.firstLight) : share)
            .disabled(!shown)
            .accessibilityHidden(!shown)
    }
}

extension AnyTransition {
    /// The same for a view that is made and taken away.
    @MainActor static var musicTVShown: AnyTransition {
        .asymmetric(insertion: .modifier(active: MusicTVShown(true, share: 0), identity: MusicTVShown(true)),
                    removal: .modifier(active: MusicTVShown(false), identity: MusicTVShown(true)))
    }
}

// MARK: - Back to a place

extension EnvironmentValues {
    /// Counts the ways back from a page to the place it was opened from.
    @Entry var musicTVReturns = 0
}

extension View {
    /// **Back on a place, the focus is on what opened the page.** The place stayed mounted under it, so tvOS does not ask for its
    /// default focus again and would land in the bar above it. `free`: nothing of the place holds the focus.
    func musicTVReturn(free: @escaping () -> Bool, take: @escaping () -> Void) -> some View { modifier(MusicTVReturn(free: free, take: take)) }
}

private struct MusicTVReturn: ViewModifier {
    let free: () -> Bool
    let take: () -> Void
    @Environment(\.musicTVReturns) private var returns

    func body(content: Content) -> some View {
        content.onChange(of: returns) { _, _ in Task { @MainActor in await bringBack() } }
    }

    /// Right after the way back the place may still report the focus it had before the page opened, and only then does tvOS put
    /// it on the bar. So one "not free" says nothing: it is over once the focus stood in the place for several looks.
    private func bringBack() async {
        var stands = 0
        for pause in [0, 60, 60, 90, 90, 120, 150, 200, 200] {
            try? await Task.sleep(for: .milliseconds(pause))
            guard !Task.isCancelled else { return }
            if free() { stands = 0; take() } else { stands += 1 }
            if stands == 4 { return }
        }
    }
}

// MARK: - From page to page

/// **A page passes over into the next one, and back** (the Player's `PageHandover`, here for every step of the stack): the new
/// page is there at once, fully drawn, and a still of the old one fades off it. The still takes neither focus nor input; a
/// press on the way takes a new still of what is on screen, so nothing jumps.
@MainActor
@Observable
final class MusicTVHandover {
    fileprivate struct Still { let id = UUID(); let view: UIView }
    fileprivate private(set) var still: Still?
    fileprivate private(set) var gone = false

    /// Called right before the pages change.
    func hold() {
        guard let view = Self.window?.snapshotView(afterScreenUpdates: false) else { return }
        let next = Still(view: view)
        still = next
        gone = false
        // The next pass: this one runs with animations off.
        DispatchQueue.main.async { [self] in
            guard still?.id == next.id else { return }
            withAnimation(Theme.reveal) { gone = true } completion: { [self] in
                if still?.id == next.id { still = nil }
            }
        }
    }

    private static var window: UIWindow? {
        UIApplication.shared.connectedScenes.compactMap { ($0 as? UIWindowScene)?.keyWindow }.first
    }
}

/// The still over the pages; empty at rest.
struct MusicTVHandoverLayer: View {
    let handover: MusicTVHandover

    var body: some View {
        if let still = handover.still {
            MusicTVStill(view: still.view)
                .id(still.id)
                .opacity(handover.gone ? 0 : 1)
                .ignoresSafeArea()
                .allowsHitTesting(false)
                .accessibilityHidden(true)
                .transition(.identity)
        }
    }
}

private struct MusicTVStill: UIViewRepresentable {
    let view: UIView
    func makeUIView(context: Context) -> UIView {
        view.isUserInteractionEnabled = false
        return view
    }
    func updateUIView(_ view: UIView, context: Context) {}
}
