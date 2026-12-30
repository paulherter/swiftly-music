import SwiftlyMusicCore
import SwiftUI

/// How loud this device plays, for the floating player's slider.
struct WideVolumeValue: Equatable {
    /// 0 to 1.
    var volume: Double
    var muted: Bool
}

@MainActor
protocol WideVolumeSource {
    /// `nil`: nobody knows a volume, so there is no slider and no loudspeaker.
    var value: WideVolumeValue? { get }
    func set(_ volume: Double)
    func toggleMute()
}

/// **The one place that knows where the volume comes from**: the player's own (`PlayerModel.volume`), on the Mac only. The iPad
/// has its buttons, and a remote device has a volume of its own (the device sheet sets it): both show no slider.
struct WideVolume: WideVolumeSource {
    /// Another device carries the sound.
    let remote: Bool

    private var player: PlayerModel? { WideMetric.desktop && !remote ? AppCore.shared.session.player : nil }

    var value: WideVolumeValue? { player.map { .init(volume: $0.volume.volume, muted: $0.volume.muted) } }

    /// Moving the slider is wanting to hear something: it lifts the mute.
    func set(_ volume: Double) {
        guard let player else { return }
        if player.volume.muted { player.setMuted(false) }
        player.setVolume(volume)
    }

    func toggleMute() {
        guard let player else { return }
        player.setMuted(!player.volume.muted)
    }
}
