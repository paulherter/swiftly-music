import Foundation
import Observation

// Same adapter as in `SwiftlyCore` (LooksImagesControllers.swift): `Sources/Shared/SupportModel.swift` runs over either core.

/// The `@MainActor @Observable` adapter of `SupportModel` (status, watch time, prompt history).
@MainActor
@Observable
public final class SupportController {
    public private(set) var status: SupportStatusInfo
    public private(set) var watchedHours: Int64

    @ObservationIgnored private let model: SupportModel

    public init(model: SupportModel) {
        self.model = model
        self.status = model.status()
        self.watchedHours = model.watchedHours()
    }

    private func reread() {
        status = model.status()
        watchedHours = model.watchedHours()
    }

    public func setStatus(_ status: SupportStatusInfo) throws { try model.setStatus(status: status); reread() }
    public func recordLaunch(now: Double) throws { try model.recordLaunch(now: now); reread() }
    /// Starts of the app on this device, counted in the core.
    public var launchCount: Int { Int(model.launchCount()) }
    public func playbackProgress(isPlaying: Bool, at: Double) throws {
        try model.playbackProgress(isPlaying: isPlaying, at: at)
        reread()
    }
    public func playbackStopped(at: Double) throws { try model.playbackStopped(at: at); reread() }
    public func recordNoticeShown(now: Double) throws { try model.recordNoticeShown(now: now) }

    public func decide(
        now: Double, isPlaying: Bool, secondsSinceLaunch: Double, platform: SupportPlatformKind, utcOffset: Int64
    ) -> SupportDecision {
        model.decide(
            now: now, isPlaying: isPlaying, secondsSinceLaunch: secondsSinceLaunch, platform: platform,
            utcOffset: utcOffset)
    }
}
