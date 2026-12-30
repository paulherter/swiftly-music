import Foundation
import Observation

/// The `@MainActor @Observable` adapter of `MusicSettingsVm`: the settings the core keeps in its typed store
/// (quality per network, loudness, lyrics, plays reported, colour from the cover, downloads on Wi-Fi only).
/// The screen reads `part` and calls the setters; the core applies them (the player reads them itself).
@MainActor
@Observable
public final class MusicSettingsModel {
    public private(set) var part: MusicSettingsPart
    /// The offered quality levels in kbit/s, 0 = original, best first.
    public let qualityLevels: [UInt32]
    /// The crossfade lengths in seconds, 0 = off (0...12).
    public let crossfadeLevels: [UInt32]
    /// The centre frequency of each equalizer band in Hz (ten, low to high).
    public let eqBandFrequencies: [Float]
    /// The presets in the order the page lists them.
    public let eqPresets: [EqPreset]

    @ObservationIgnored private let vm: MusicSettingsVm
    @ObservationIgnored private var seen: UInt64

    public init(vm: MusicSettingsVm) {
        self.vm = vm
        self.seen = vm.version()
        self.part = vm.part()
        self.qualityLevels = vm.qualityLevels()
        self.crossfadeLevels = vm.crossfadeLevels()
        self.eqBandFrequencies = vm.eqBandFrequencies()
        self.eqPresets = vm.eqPresets()
        keepLyrics()
    }

    /// iPhone, iPad, Mac and Apple TV have no switch for the lyrics any more: whoever had them off, here or on another device, has them again.
    private func keepLyrics() {
        #if os(iOS) || os(tvOS)
        if !part.lyrics { vm.send(intent: .setLyrics(on: true)) }
        #endif
    }

    public func setQualityWifi(_ kbps: UInt32) { vm.send(intent: .setQualityWifi(kbps: kbps)) }
    public func setQualityCellular(_ kbps: UInt32) { vm.send(intent: .setQualityCellular(kbps: kbps)) }
    /// `part.qualityDownloadKbps`: what loads from now on; files on the device stay as they are.
    public func setQualityDownload(_ kbps: UInt32) { vm.send(intent: .setQualityDownload(kbps: kbps)) }
    public func setLoudnessLevelling(_ on: Bool) { vm.send(intent: .setLoudnessLevelling(on: on)) }
    public func setLyrics(_ on: Bool) { vm.send(intent: .setLyrics(on: on)) }
    public func setLyricsOnline(_ on: Bool) { vm.send(intent: .setLyricsOnline(on: on)) }
    public func setScrobble(_ on: Bool) { vm.send(intent: .setScrobble(on: on)) }
    /// Swiftly Connect: this device shows what plays on the others, and they show it. Kept on this device only.
    public func setSwiftlyConnect(_ on: Bool) { vm.send(intent: .setSwiftlyConnect(on: on)) }
    /// "Ähnliche Musik weiterspielen": the radio tops the queue up when an album or playlist ends.
    public func setAutoplaySimilar(_ on: Bool) { vm.send(intent: .setAutoplaySimilar(on: on)) }
    public func setCoverTint(_ on: Bool) { vm.send(intent: .setCoverTint(on: on)) }
    public func setWifiOnlyDownloads(_ on: Bool) { vm.send(intent: .setWifiOnlyDownloads(on: on)) }
    /// "Nur Heruntergeladenes": the library shows only downloaded content, also with network.
    public func setDownloadedOnly(_ on: Bool) { vm.send(intent: .setDownloadedOnly(on: on)) }
    public func setCrossfade(_ seconds: UInt32) { vm.send(intent: .setCrossfade(seconds: seconds)) }
    public func setEqPreset(_ preset: EqPreset) { vm.send(intent: .setEqPreset(preset: preset)) }
    /// One band of the own curve in whole dB (a fixed preset is copied into "Eigene" first, by the core).
    public func setEqBand(_ band: Int, db: Int) { vm.send(intent: .setEqBand(band: UInt32(band), db: Int32(db))) }
    public func setSmartBudget(_ budget: SmartBudget) { vm.send(intent: .setSmartBudget(budget: budget)) }
    public func setSmartKind(_ kind: SmartKind, on: Bool) { vm.send(intent: .setSmartKind(kind: kind, on: on)) }
    /// After a settings sync: read the store again.
    public func reload() { vm.send(intent: .reload) }

    /// Returns when the calling Task is cancelled.
    public func observe() async {
        let bit = partMusicSettings()
        await observeChanges(from: seen, changed: { [vm] seen in try await vm.changed(seen: seen) }) { change in
            if change.parts & bit != 0 { part = vm.part(); keepLyrics() }
        }
    }
}
