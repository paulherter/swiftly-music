#if DEBUG
import SwiftUI
import UIKit

/// Proof run only: `-MusicProofOverscroll <pt>` pulls the enclosing scroll view that far past its top (no touch needed),
/// `-MusicProofOverscroll end` pushes it to the very end plus 250 pt of bounce. Put it as a background inside scroll content.
struct ProofOverscroll: UIViewRepresentable {
    func makeUIView(context: Context) -> UIView { Probe() }
    func updateUIView(_ view: UIView, context: Context) {}

    private final class Probe: UIView {
        private var done = false
        override func didMoveToWindow() {
            super.didMoveToWindow()
            guard window != nil, !done, let word = UserDefaults.standard.string(forKey: "MusicProofOverscroll") else { return }
            let pt = word == "end" ? -250 : (Double(word) ?? 0)
            done = true
            DispatchQueue.main.asyncAfter(deadline: .now() + 9) { [weak self] in
                var node: UIView? = self
                while let current = node, !(current is UIScrollView) { node = current.superview }
                guard let scroll = node as? UIScrollView else { return }
                if pt >= 0 {
                    scroll.setContentOffset(CGPoint(x: 0, y: -scroll.adjustedContentInset.top - pt), animated: false)
                } else {
                    let end = scroll.contentSize.height - scroll.bounds.height + scroll.adjustedContentInset.bottom
                    scroll.setContentOffset(CGPoint(x: 0, y: end - pt), animated: false)
                }
            }
        }
    }
}
#endif
