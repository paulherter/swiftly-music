import SwiftlyDesign
import SwiftlyMusicCore
import SwiftUI

/// "Wiedergabe" on the iPad.
struct WidePlaybackPage: View {
    private var settings: MusicSettingsModel { AppCore.shared.session.settings }

    var body: some View {
        WideSettingsFrame(title: String(localized: "Wiedergabe")) {
            SettingGroup(title: "Qualität") {
                WideDeeperRow(page: .qualityWifi, symbol: "wifi", title: Text("Im WLAN"), value: MusicQuality.name(settings.part.qualityWifiKbps))
                WideDeeperRow(page: .qualityCellular, symbol: "cellularbars", title: Text("Mobil"),
                              value: MusicQuality.name(settings.part.qualityCellularKbps))
            }
            SettingGroup(title: "Ablauf") {
                SwiftlyRow(.toggle, symbol: "music.note.list", title: Text("Ähnliche Musik weiterspielen"),
                           isOn: Binding(get: { settings.part.autoplaySimilar }, set: settings.setAutoplaySimilar))
                SwiftlyRow(.toggle, symbol: "speaker.wave.2", title: Text("Lautstärke angleichen"),
                           isOn: Binding(get: { settings.part.loudnessLevelling }, set: settings.setLoudnessLevelling))
                WideDeeperRow(page: .crossfade, symbol: "arrow.left.arrow.right", title: Text("Überblenden"), value: WideCrossfadePage.words(Int(settings.part.crossfadeS)))
                WideDeeperRow(page: .equalizer, symbol: "slider.horizontal.3", title: Text("Equalizer"),
                              value: MusicSettingsWords.preset(settings.part.eqPreset))
            }
            SettingGroup(title: "Songtext") {
                SwiftlyRow(.toggle, symbol: "globe", title: Text("Songtexte aus dem Netz"),
                           isOn: Binding(get: { settings.part.lyricsOnline }, set: settings.setLyricsOnline))
            }
            SettingGroup(title: "Server") {
                SwiftlyRow(.toggle, symbol: "chart.bar", title: Text("Wiedergaben melden"),
                           isOn: Binding(get: { settings.part.scrobble }, set: settings.setScrobble))
            }
        }
    }
}

/// The quality over Wi-Fi, over mobile data, or of what is downloaded.
struct WideQualityPage: View {
    enum Kind { case wifi, cellular, download }

    let kind: Kind
    private var settings: MusicSettingsModel { AppCore.shared.session.settings }

    private var current: UInt32 {
        switch kind {
        case .wifi: settings.part.qualityWifiKbps
        case .cellular: settings.part.qualityCellularKbps
        case .download: settings.part.qualityDownloadKbps
        }
    }

    private var title: String {
        switch kind {
        case .wifi: String(localized: "Im WLAN")
        case .cellular: String(localized: "Mobil")
        case .download: String(localized: "Qualität")
        }
    }

    var body: some View {
        WideChoicePage(title: title, choices: settings.qualityLevels, label: { MusicQuality.name($0) }, isSelected: { $0 == current }) { kbps in
            switch kind {
            case .wifi: settings.setQualityWifi(kbps)
            case .cellular: settings.setQualityCellular(kbps)
            case .download: settings.setQualityDownload(kbps)
            }
        }
    }
}

/// "Überblenden": whole seconds from "Aus" to twelve.
struct WideCrossfadePage: View {
    private var settings: MusicSettingsModel { AppCore.shared.session.settings }
    private var seconds: Int { Int(settings.part.crossfadeS) }
    private var most: Int { Int(settings.crossfadeLevels.max() ?? 12) }

    static func words(_ seconds: Int) -> String {
        seconds == 0 ? String(localized: "Aus") : String(localized: "\(seconds) Sekunden")
    }

    var body: some View {
        WideSettingsFrame(title: String(localized: "Überblenden")) {
            CardView {
                VStack(alignment: .leading, spacing: 0) {
                    Text(verbatim: Self.words(seconds))
                        .growing(SwiftlyTokens.TypeScale.headingCategory.size, .semibold)
                        .monospacedDigit()
                        .foregroundStyle(Theme.font)
                        .accessibilityHidden(true)
                    StepSlider(axis: .horizontal, range: 0 ... most, value: seconds, origin: 0, detent: 0,
                               label: Text("Überblenden"), spoken: Text(verbatim: Self.words(seconds)),
                               commit: { settings.setCrossfade(UInt32($0)) })
                    HStack {
                        Text("Aus")
                        Spacer()
                        Text(verbatim: Self.words(most))
                    }
                    .growing(12)   // token-lint: allow as the equalizer's frequencies
                    .foregroundStyle(Theme.fontVeryQuiet)
                    .accessibilityHidden(true)
                }
                .padding(.horizontal, SwiftlyTokens.Spacing.page)
                .padding(.top, SwiftlyTokens.Spacing.page)
                .padding(.bottom, SwiftlyTokens.Spacing.md)
            }
            // A card brings no room of its own above it, unlike a group.
            .padding(.top, Theme.firstGroupTrim)
        }
    }
}

/// "Equalizer": the presets, and the ten bands of the curve that plays now. Moving a band lands on "Eigene" (the core's rule). A
/// double click sets a band to 0; with a keyboard up and down move the band that has the focus, left and right go to the next.
struct WideEqualizerPage: View {
    private var settings: MusicSettingsModel { AppCore.shared.session.settings }
    private var part: MusicSettingsPart { settings.part }

    var body: some View {
        WideSettingsFrame(title: String(localized: "Equalizer")) {
            presets
            CardView {
                WideEqualizerBands(track: WideMetric.bandTrack)
                .padding(.horizontal, WideMetric.bandInset)
                .padding(.top, SwiftlyTokens.Spacing.page)
                .frame(minHeight: WideMetric.equalizer, alignment: .top)
            }
        }
    }

    private var presets: some View {
        SwiftlyFlowLayout {
            ForEach(settings.eqPresets, id: \.self) { preset in
                SwiftlyChip(MusicSettingsWords.preset(preset), selected: part.eqPreset == preset) {
                    if part.eqPreset != preset { SwiftlyHaptics.select() }
                    settings.setEqPreset(preset)
                }
            }
        }
        .musicParts()
        .padding(.horizontal, Theme.margin(wide: true))
        .padding(.top, Theme.firstGroupTrim)
        .padding(.bottom, SwiftlyTokens.Spacing.gridRow)
    }
}

/// The ten bands of the curve that plays now, side by side.
struct WideEqualizerBands: View {
    /// How far a band goes from -12 to +12, the handle's halves included.
    let track: CGFloat
    @FocusState private var focused: Int?
    private var settings: MusicSettingsModel { AppCore.shared.session.settings }
    private var part: MusicSettingsPart { settings.part }
    private static let most = 12

    var body: some View {
        HStack(spacing: 0) {
            ForEach(Array(settings.eqBandFrequencies.enumerated()), id: \.offset) { band, hertz in
                if band > 0 { Spacer(minLength: 0) }
                column(band, hertz)
            }
        }
    }

    private func gain(_ band: Int) -> Int { band < part.eqGains.count ? Int(part.eqGains[band].rounded()) : 0 }

    private func move(_ band: Int, _ db: Int) {
        let next = min(max(db, -Self.most), Self.most)
        if next != gain(band) { settings.setEqBand(band, db: next) }
    }

    private func column(_ band: Int, _ hertz: Float) -> some View {
        let db = gain(band)
        let sign = MusicSettingsWords.signed(db)
        return VStack(spacing: SwiftlyTokens.Spacing.xs) {
            Text(verbatim: sign)
                .growing(SwiftlyTokens.TypeScale.captionDefault.size, .semibold)
                .monospacedDigit()
                .lineLimit(1)
                .foregroundStyle(db == 0 ? Theme.fontQuiet : Theme.font)
                .accessibilityHidden(true)
            StepSlider(axis: .vertical, range: -Self.most ... Self.most, value: db, origin: 0, detent: 0,
                       label: Text(verbatim: MusicSettingsWords.spokenFrequency(hertz)),
                       spoken: Text(String(localized: "\(sign) dB bei \(MusicSettingsWords.spokenFrequency(hertz))")),
                       commit: { move(band, $0) })
                .frame(height: track)
                .contentShape(Rectangle())
                .focusable(interactions: .edit)
                .focusEffectDisabled()   // the frequency under the band lights up instead
                .focused($focused, equals: band)
                .onKeyPress(keys: [.upArrow, .downArrow, .leftArrow, .rightArrow], phases: [.down, .repeat]) { press(band, $0.key) }
                .simultaneousGesture(TapGesture(count: 2).onEnded { move(band, 0) })
                .simultaneousGesture(TapGesture().onEnded { focused = band })
            Text(verbatim: MusicSettingsWords.shortFrequency(hertz))
                .growing(12)   // token-lint: allow as on the iPhone's page
                .lineLimit(1)
                .foregroundStyle(focused == band ? Theme.font : Theme.fontVeryQuiet)
                .padding(.top, SwiftlyTokens.Spacing.sm)
                .accessibilityHidden(true)
        }
        .frame(width: WideMetric.band)
    }

    private func press(_ band: Int, _ key: KeyEquivalent) -> KeyPress.Result {
        switch key {
        case .upArrow: move(band, gain(band) + 1)
        case .downArrow: move(band, gain(band) - 1)
        case .leftArrow: focused = max(band - 1, 0)
        case .rightArrow: focused = min(band + 1, settings.eqBandFrequencies.count - 1)
        default: return .ignored
        }
        return .handled
    }
}
