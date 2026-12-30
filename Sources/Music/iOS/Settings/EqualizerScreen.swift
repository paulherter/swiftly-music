import SwiftlyDesign
import SwiftUI
import SwiftlyMusicCore

/// **Equalizer**, the subpage behind Einstellungen > Wiedergabe: the presets as chips, and the ten
/// bands of the curve that plays now as vertical sliders (-12 to +12 dB).
///
/// Built from the Player's settings parts (`CardView`, `fadingUnderSubpageHeader`)
/// and the settings' own `StepSlider`. The core keeps everything (`playback.eq_preset`, `playback.eq_custom`) and
/// tells the player live; the page reads `part` and sends intents. Moving a band of a fixed preset copies that preset
/// into "Eigene" and selects it (the core's rule), so the sliders always show the curve you hear.
struct EqualizerScreen: View {
    /// Space the mini player takes at the bottom (the page has no tab bar).
    var bottomClearance: CGFloat = 0
    @Environment(\.dismiss) private var back
    @Environment(\.wide) private var wide
    @Environment(\.horizontalSizeClass) private var sizeClass
    @ScaledMetric(relativeTo: .body) private var bandHeight: CGFloat = 238   // token-lint: allow template: the bands' track

    private let session = AppCore.shared.session
    private var settings: MusicSettingsModel { session.settings }
    private var part: MusicSettingsPart { settings.part }

    var body: some View {
        ZStack(alignment: .top) {
            Theme.reason.ignoresSafeArea()
            ScrollViewReader { proxy in
                ScrollView {
                    VStack(alignment: .leading, spacing: 0) {
                        presets
                        curve.id("curve")
                    }
                    // Regular width (iPad): the groups stand centred at the read width, as on the other settings pages.
                    .musicReadColumn(wide: Theme.isWide(sizeClass))
                    .padding(.bottom, SwiftlyTokens.Spacing.xl + SwiftlyTokens.Spacing.lg + bottomClearance)
                }
                .scrollIndicators(.hidden)
                #if DEBUG
                // Proof run only (`-MusicProofEqScroll 1`): headless runs have no touch input to scroll with.
                .task {
                    guard UserDefaults.standard.string(forKey: "MusicProofEqScroll") != nil else { return }
                    try? await Task.sleep(for: .seconds(1))
                    proxy.scrollTo("curve", anchor: .center)
                }
                #endif
            }
            .fadingUnderSubpageHeader(title: String(localized: "Equalizer")) { back() }
        }
        .toolbar(.hidden, for: .navigationBar)
        .background(MusicSwipeBack())
    }

    // MARK: Presets

    /// The presets as chips in two rows that scroll together (template „Equalizer“).
    private var presets: some View {
        let all = settings.eqPresets, half = (all.count + 1) / 2
        return ScrollView(.horizontal, showsIndicators: false) {
            VStack(alignment: .leading, spacing: SwiftlyTokens.Spacing.sm) {
                row(all.prefix(half))
                row(all.dropFirst(half))
            }
            .padding(.horizontal, Theme.margin(wide: wide))
        }
        .musicParts()
        .padding(.top, SwiftlyTokens.Spacing.xs)
        .padding(.bottom, SwiftlyTokens.Spacing.xl)
    }

    private func row(_ presets: ArraySlice<EqPreset>) -> some View {
        HStack(spacing: SwiftlyTokens.Spacing.sm) {
            ForEach(presets, id: \.self) { preset in
                SwiftlyChip(MusicSettingsWords.preset(preset), selected: part.eqPreset == preset) {
                    if part.eqPreset != preset { SwiftlyHaptics.select() }
                    settings.setEqPreset(preset)
                }
            }
        }
    }

    // MARK: Curve

    private var curve: some View {
        let gains = (0 ..< settings.eqBandFrequencies.count).map { band in
            band < part.eqGains.count ? Int(part.eqGains[band].rounded()) : 0
        }
        return VStack(alignment: .leading, spacing: 0) {
            CardView {
                HStack(spacing: 0) {
                    ForEach(Array(gains.enumerated()), id: \.offset) { band, db in
                        column(band: band, db: db)
                    }
                }
                .padding(.vertical, Theme.rowPadV)
                .padding(.horizontal, Theme.tileSpacing / 2)
            }
        }
    }

    private func column(band: Int, db: Int) -> some View {
        let hertz = band < settings.eqBandFrequencies.count ? settings.eqBandFrequencies[band] : 0
        let sign = MusicSettingsWords.signed(db)
        return VStack(spacing: 6) {   // token-lint: allow value, handle and frequency of one band
            Text(verbatim: sign)
                .growing(12, .medium)
                .monospacedDigit()
                .lineLimit(1)
                .minimumScaleFactor(0.6)   // token-lint: allow a band is a tenth of the card
                .foregroundStyle(db == 0 ? Theme.fontVeryQuiet : Theme.font)
                .accessibilityHidden(true)
            StepSlider(axis: .vertical, range: -12 ... 12, value: db, origin: 0, detent: 0,
                       label: Text(verbatim: MusicSettingsWords.spokenFrequency(hertz)),
                       spoken: Text(String(localized: "\(sign) dB bei \(MusicSettingsWords.spokenFrequency(hertz))")),
                       commit: { settings.setEqBand(band, db: $0) })
                .frame(height: bandHeight)
            Text(verbatim: MusicSettingsWords.shortFrequency(hertz))
                .growing(12)
                .lineLimit(1)
                .minimumScaleFactor(0.6)   // token-lint: allow a band is a tenth of the card
                .foregroundStyle(Theme.fontVeryQuiet)
                .accessibilityHidden(true)
        }
        .frame(maxWidth: .infinity)
    }

    // MARK: Words

    static func presetName(_ preset: EqPreset) -> String { MusicSettingsWords.preset(preset) }
}
