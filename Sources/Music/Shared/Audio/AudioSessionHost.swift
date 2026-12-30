import AVFoundation
import SwiftlyMusicCore
import os

#if os(iOS) || os(tvOS)

/// **The audio session of Swiftly Music.** Category `.playback` with the long-form route policy (AirPlay 2
/// buffering, Bluetooth and the car), activated when music really starts (a queue that comes back paused with the
/// app leaves another app's music alone) and released when the queue is over. It asks for the track's sample rate (a USB DAC then runs at the file's rate; checked on the device)
/// and turns what the system does into intents for the player: an interruption pauses or resumes, an
/// unplugged output pauses.
@MainActor
final class AudioSessionHost {
    static let shared = AudioSessionHost()

    private static let log = Logger(subsystem: "de.paulherter.swiftly.music", category: "session")

    private weak var player: PlayerModel?
    private var observers: [NSObjectProtocol] = []
    private var active = false
    /// Music is meant to sound; the queue's end takes it back.
    private var wanted = false
    private var sampleRate: Double?

    private init() {}

    /// Connects the system events to `player` (once, when the player exists).
    func attach(_ player: PlayerModel) {
        self.player = player
        guard observers.isEmpty else { return }
        let center = NotificationCenter.default
        observers.append(
            center.addObserver(forName: AVAudioSession.interruptionNotification, object: nil, queue: .main) { [weak self] note in
                let kind = (note.userInfo?[AVAudioSessionInterruptionTypeKey] as? UInt).flatMap(AVAudioSession.InterruptionType.init)
                let options = (note.userInfo?[AVAudioSessionInterruptionOptionKey] as? UInt).map(AVAudioSession.InterruptionOptions.init)
                MainActor.assumeIsolated { self?.interruption(kind, options) }
            })
        observers.append(
            center.addObserver(forName: AVAudioSession.routeChangeNotification, object: nil, queue: .main) { [weak self] note in
                let reason = (note.userInfo?[AVAudioSessionRouteChangeReasonKey] as? UInt).flatMap(AVAudioSession.RouteChangeReason.init)
                MainActor.assumeIsolated { self?.routeChange(reason) }
            })
        observers.append(
            // The system's audio service started over: the session is new and inactive, the sink builds its output anew.
            center.addObserver(forName: AVAudioSession.mediaServicesWereResetNotification, object: nil, queue: .main) { [weak self] _ in
                MainActor.assumeIsolated { self?.active = false }
            })
    }

    private func interruption(_ kind: AVAudioSession.InterruptionType?, _ options: AVAudioSession.InterruptionOptions?) {
        switch kind {
        case .began:
            Self.log.notice("interruption began")
            // The system took the session (a call): the next play has to activate it again.
            active = false
            player?.interruptionBegan()
        case .ended:
            let resume = options?.contains(.shouldResume) ?? false
            Self.log.notice("interruption ended resume=\(resume)")
            player?.interruptionEnded(shouldResume: resume)
        default: break
        }
    }

    private func routeChange(_ reason: AVAudioSession.RouteChangeReason?) {
        if reason == .oldDeviceUnavailable {
            Self.log.notice("output unplugged")
            player?.outputLost()
        }
    }

    // MARK: Called by the sink (any thread)

    /// The rate of the song that is loaded. Only a hint for the hardware, it takes no other app's output.
    nonisolated func prepare(sampleRate: Double) {
        Task { @MainActor in
            self.sampleRate = sampleRate
            if self.active { self.askForRate() }
        }
    }

    /// Music starts or goes on: category, preferred rate, active.
    nonisolated func play() {
        Task { @MainActor in
            self.wanted = true
            await self.activate()
        }
    }

    /// The queue is over (or stopped): hands the audio focus back.
    nonisolated func finish() {
        Task { @MainActor in
            self.wanted = false
            self.deactivate()
        }
    }

    /// A hint: the hardware may keep its own rate; the route decides (a DAC follows).
    private func askForRate() {
        guard let sampleRate else { return }
        do { try AVAudioSession.sharedInstance().setPreferredSampleRate(sampleRate) } catch {
            Self.log.error("rate refused: \(String(describing: error), privacy: .public)")
        }
    }

    private func activate() async {
        guard !active else { return }
        let session = AVAudioSession.sharedInstance()
        do {
            try session.setCategory(.playback, mode: .default, policy: .longFormAudio, options: [])
            askForRate()
            if #available(iOS 27.0, tvOS 27.0, *) {
                // Long-form routing may ask the person for an output (AirPlay) before it starts.
                _ = try await session.activate(options: [])
            } else {
                try session.setActive(true)
            }
            active = true
            // Stopped while the system was asked.
            if !wanted { return deactivate() }
            Self.log.notice("session active rate=\(session.sampleRate, format: .fixed(precision: 0)) preferred=\(self.sampleRate ?? 0, format: .fixed(precision: 0))")
        } catch {
            Self.log.error("session failed: \(String(describing: error), privacy: .public)")
        }
    }

    private func deactivate() {
        guard active else { return }
        active = false
        do { try AVAudioSession.sharedInstance().setActive(false, options: .notifyOthersOnDeactivation) } catch {
            Self.log.error("deactivate failed: \(String(describing: error), privacy: .public)")
        }
    }
}
#else
/// macOS has no audio session: the system mixes and routes by itself, so the host only keeps the seam the sink calls.
@MainActor
final class AudioSessionHost {
    static let shared = AudioSessionHost()
    private init() {}
    func attach(_ player: PlayerModel) {}
    nonisolated func prepare(sampleRate: Double) {}
    nonisolated func play() {}
    nonisolated func finish() {}
}
#endif
