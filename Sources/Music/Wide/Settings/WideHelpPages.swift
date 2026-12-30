import JellyfinKit
import SwiftlyDesign
import SwiftlyMusicCore
import SwiftUI

/// "Aussehen": the looks and the colour from the cover.
struct WideLookPage: View {
    private var settings: MusicSettingsModel { AppCore.shared.session.settings }

    var body: some View {
        WideSettingsFrame(title: String(localized: "Aussehen")) {
            MusicLooks(margin: Theme.margin(wide: true))
                .padding(.top, Theme.firstGroupTrim + SwiftlyTokens.Spacing.sm)
            SettingGroup(title: "Farben") {
                SwiftlyRow(.toggle, symbol: "square.stack", title: Text("Farbe aus dem Cover"),
                           isOn: Binding(get: { settings.part.coverTint }, set: settings.setCoverTint))
            }
        }
    }
}

/// "Hilfe".
struct WideHelpPage: View {
    @Environment(\.openURL) private var open
    /// Music's page in the App Store. It has none yet, and `Community.appStoreRating` is the Player's: the row waits for it.
    static let rating: URL? = nil

    var body: some View {
        WideSettingsFrame(title: String(localized: "Hilfe")) {
            SettingGroup(title: "Problem") {
                WideDeeperRow(page: .report, symbol: "ladybug", title: Text("Fehler melden"))
                SwiftlyRow(.navigation, symbol: "bubble.left.and.bubble.right", title: Text("Discord beitreten"), action: { open(Community.discord) })
            }
            SettingGroup(title: "Swiftly") {
                WideDeeperRow(page: .news, symbol: "sparkle", title: Text("Was ist neu"), value: WideNewsPage.version)
                if let rating = Self.rating {
                    SwiftlyRow(.navigation, symbol: "star", title: Text("Swiftly bewerten"), action: { open(rating) })
                }
                WideDeeperRow(page: .licenses, symbol: "text.book.closed", title: Text("Open-Source-Lizenzen"))
            }
        }
    }
}

/// "Fehler melden": the report on GitHub, or only the log file.
struct WideReportPage: View {
    @Environment(\.openURL) private var open
    /// The file the share sheet shows.
    @State private var logFile: MusicLogFile?

    var body: some View {
        WideSettingsFrame(title: String(localized: "Fehler melden"), flush: true) {
            SettingGroup {
                SwiftlyRow(.navigation, symbol: "ladybug", title: Text("Auf GitHub melden"), under: Text("Mit deiner App-Version"),
                           action: { open(MusicVersion.errorReport) })
                SwiftlyRow(.navigation, symbol: "square.and.arrow.up", title: Text("Protokoll teilen"),
                           under: Text("Die letzte Stunde, ohne Zugangsdaten"), action: { logFile = MusicLogFile.write() })
            }
        }
        .sheet(item: $logFile) { file in MusicShareSheet(file: file.url).presentationDetents([.medium, .large]) }   // glass-ok: the system share sheet (UIActivityViewController) is the one system sheet we keep
    }
}

/// "Was ist neu": what Music can do, a line each.
struct WideNewsPage: View {
    static var version: String { Bundle.main.infoDictionary?["CFBundleShortVersionString"] as? String ?? "" }

    private struct Line: Identifiable {
        let symbol: String
        let text: LocalizedStringKey
        var id: String { symbol }
    }

    private let lines = [
        Line(symbol: "waveform", text: "Deine Musik vom eigenen Server"),
        Line(symbol: "music.mic", text: "Songtexte, die mitlaufen"),
        Line(symbol: "arrow.down.circle", text: "Smart Downloads"),
        Line(symbol: "slider.horizontal.3", text: "Equalizer und Überblenden"),
    ]

    var body: some View {
        WideSettingsFrame(title: String(localized: "Was ist neu"), width: WideMetric.settingsRead) {
            VStack(alignment: .leading, spacing: 0) {
                Text(verbatim: Self.version)
                    .growing(SwiftlyTokens.TypeScale.headingState.size, .semibold)
                    .foregroundStyle(Theme.font)
                    .accessibilityAddTraits(.isHeader)
                    .padding(.bottom, SwiftlyTokens.Spacing.sm)
                ForEach(lines) { line in
                    HStack(spacing: SwiftlyTokens.Spacing.lg) {
                        Image(icon: line.symbol, size: Theme.rowSymbolSize)
                            .font(.app(size: Theme.rowSymbolSize))
                            .foregroundStyle(Theme.accent)
                            .frame(width: WideMetric.newsGlyph)
                            .accessibilityHidden(true)
                        Text(line.text)
                            .growing(SwiftlyTokens.TypeScale.labelRowTitle.size)
                            .foregroundStyle(Theme.font)
                    }
                    .frame(minHeight: WideMetric.newsRow)
                }
            }
            .padding(.horizontal, Theme.margin(wide: true))
            .padding(.top, Theme.firstGroupTrim)
        }
    }
}

/// "Open-Source-Lizenzen": the Player's rows and texts, with the parts that are in Music.
struct WideLicensesPage: View {
    private let parts = LicenseState.shared?.music ?? []

    var body: some View {
        WideSettingsFrame(title: String(localized: "Open-Source-Lizenzen"), width: WideMetric.settingsRead) {
            VStack(alignment: .leading, spacing: 0) {
                if parts.isEmpty {
                    Text("Die Lizenzliste fehlt in dieser Fassung. Du findest sie auf GitHub in THIRD-PARTY-NOTICES.md.")
                        .growing(SwiftlyTokens.TypeScale.labelRowTitle.size)
                        .foregroundStyle(Theme.fontQuiet)
                        .padding(.horizontal, Theme.margin(wide: true))
                } else {
                    CardView {
                        ForEach(parts) { part in
                            LicenseRow(title: part.name, under: part.subline, target: LicenseRoute(id: part.id), last: part.id == parts.last?.id)
                        }
                    }
                }
            }
            .padding(.top, Theme.firstGroupTrim)
        }
    }
}
