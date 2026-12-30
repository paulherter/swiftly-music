#if DEBUG
import Foundation
import UIKit

/// DEBUG only: `-MusicProofWatch <seconds>` prints what plays, whether it runs and where it stands, once a second. A picture
/// shows one moment; this shows that a tapped song starts and its time counts.
@MainActor
enum MusicProofWatch {
    static func run() async {
        if UserDefaults.standard.bool(forKey: "MusicProofAnimations") { Task { await animations() } }
        for second in 0 ..< UserDefaults.standard.integer(forKey: "MusicProofWatch") {
            if let now = AppCore.shared.nowPlaying.source {
                fputs("[music-ui] watch \(second)s \"\(now.title)\" \(now.isPlaying ? "plays" : "rests") at \(String(format: "%.1f", now.position)) of \(Int(now.duration))\n", stderr)
            } else { fputs("[music-ui] watch \(second)s nothing\n", stderr) }
            fflush(stdout)
            try? await Task.sleep(for: .seconds(1))
            if Task.isCancelled { return }
        }
    }

    /// `-MusicProofAnimations 1`: names what is still animating long after the start; at rest nothing may run, a paused one has speed 0.
    private static func animations() async {
        try? await Task.sleep(for: .seconds(8))
        func walk(_ layer: CALayer, _ outer: (speed: Float, light: Float)) {
            let speed = outer.speed * layer.speed, light = layer.isHidden ? 0 : outer.light * layer.opacity
            for key in layer.animationKeys() ?? [] {
                guard let one = layer.animation(forKey: key) else { continue }
                let owner = (layer.delegate as? UIView).map { String(describing: type(of: $0)) } ?? "-"
                NSLog("[music-anim] speed %.1f light %.2f %@ %@ lasts %.1f repeats %.0f for %.1f in %@ %@", speed * one.speed, light, key, String(describing: type(of: one)), one.duration,
                      one.repeatCount, one.repeatDuration, owner, NSCoder.string(for: layer.frame))
            }
            layer.sublayers?.forEach { walk($0, (speed, light)) }
        }
        for scene in UIApplication.shared.connectedScenes.compactMap({ $0 as? UIWindowScene }) { scene.windows.forEach { walk($0.layer, (1, 1)) } }
        NSLog("[music-anim] end")
    }
}
#endif
