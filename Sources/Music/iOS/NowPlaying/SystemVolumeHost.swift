import MediaPlayer
import UIKit

/// The system's volume view, out of sight: while it is in the window the system's own volume pop-up stays away
/// (`VolumeBarHider`, Sonos carries the sound).
///
/// **It must never be seen.** An `MPVolumeView` lays its slider out at its own width whatever its frame and does not clip
/// it, so the view sits in a 1 pt box that clips, far off the screen's left edge.
@MainActor
enum SystemVolumeHost {
    /// How far left the box sits: off any screen, still in the window.
    static let away: CGFloat = -10_000   // token-lint: allow off-screen parking, not a layout value

    static func box() -> UIView {
        let box = UIView(frame: CGRect(x: 0, y: 0, width: 1, height: 1))
        box.clipsToBounds = true
        box.alpha = 0.01
        box.isUserInteractionEnabled = false
        box.accessibilityElementsHidden = true
        let view = MPVolumeView(frame: box.bounds)
        box.addSubview(view)
        return box
    }
}
