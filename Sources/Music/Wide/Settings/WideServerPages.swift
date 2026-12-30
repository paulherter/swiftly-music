import JellyfinKit
import SwiftlyDesign
import SwiftlyMusicCore
import SwiftUI

/// "Server": the server in use, how it answers, signing in again, and the headers of a gateway in front of it.
struct WideServerPage: View {
    private let session = AppCore.shared.session
    @Environment(\.musicSignInAgain) private var signInAgain
    @State private var checking = false
    @State private var answer = ""
    /// Counts up for every check.
    @State private var check = 0
    /// How many headers go out; counted again when the page behind the row closes.
    @State private var headers = 0
    private var active: AccountRow? { session.accounts.rows.first(where: \.active) }

    private struct Run: Equatable {
        let account: String?
        let check: Int
    }

    var body: some View {
        WideSettingsFrame(title: String(localized: "Server")) {
            SettingGroup(title: "Server") {
                SwiftlyRow(.action, symbol: "server.rack", title: Text(verbatim: active?.serverName ?? ""),
                           under: Text(verbatim: active.map { $0.serverDescription.isEmpty ? $0.service.brandName : $0.serverDescription } ?? " "),
                           trailingSymbol: "arrow.clockwise", action: { if !checking { check += 1 } })
                    .accessibilityHint(Text("Verbindung prüfen"))
                // A server that does not answer stays grey: a state, not an alarm.
                SwiftlyRow(.value, symbol: "powerplug", title: Text("Verbindung"), value: checking ? nil : answer, custom: {
                    if checking { SwiftlySpinner(diameter: SwiftlyPartsTheme.spinnerSmall) }
                })
                SwiftlyRow(.navigation, symbol: "key", title: Text("Neu anmelden"), action: { signInAgain() })
            }
            SettingGroup(title: "Erweitert") {
                WideDeeperRow(page: .headers, symbol: "key", title: Text("Eigene Header"),
                              value: headers == 0 ? String(localized: "Keine") : headers.formatted())
            }
        }
        .onAppear(perform: count)
        .onChange(of: active?.key) { count() }
        // Asked as the page opens, for another account, and on the reload mark.
        .task(id: Run(account: active?.key, check: check)) { await run() }
    }

    private func count() { headers = session.ownHeaders(account: active?.key ?? "").count }

    private func run() async {
        checking = true
        let result = await session.checkConnection()
        guard !Task.isCancelled else { return }
        answer = switch result {
        case .ok(let ms, _): "\(ms) ms"
        case .unauthorized: String(localized: "Nicht angemeldet")
        case .unreachable, .error: String(localized: "Nicht erreichbar")
        }
        checking = false
    }
}

/// "Eigene Header": the names, every value as dots only. A tap replaces or removes one.
struct WideHeadersPage: View {
    static let dots = "••••••••"

    private let session = AppCore.shared.session
    @State private var headers: [SwiftlyMusicCore.OwnHeader] = []
    private var account: String { session.accounts.rows.first(where: \.active)?.key ?? "" }

    var body: some View {
        WideSettingsFrame(title: String(localized: "Eigene Header"), flush: true) {
            if !headers.isEmpty {
                SettingGroup {
                    ForEach(headers, id: \.name) { header in
                        SwiftlyRow(.value, symbol: "key", title: Text(verbatim: header.name), value: Self.dots, action: { ask(header) })
                            .accessibilityLabel(Text(verbatim: header.name))
                    }
                }
            }
            Button { ask(nil) } label: {
                HStack(spacing: SwiftlyTokens.Spacing.sm) {
                    Image(icon: "plus").accessibilityHidden(true)
                    Text("Header hinzufügen")
                }
            }
            .buttonStyle(.secondary(size: .regular))
            .frame(maxWidth: WideMetric.settingsButton)
            .padding(.horizontal, Theme.margin(wide: true))
            .padding(.top, SwiftlyTokens.Spacing.groupTop)
        }
        .onAppear(perform: load)
        .onChange(of: account) { load() }
    }

    private func load() { headers = session.ownHeaders(account: account) }

    private func ask(_ header: SwiftlyMusicCore.OwnHeader?) { WideOwnHeaders.ask(header, account: account, changed: load) }
}

/// Changing a server's own headers.
@MainActor
enum WideOwnHeaders {
    /// Header values are credentials: they go to the core and nowhere else.
    static func ask(_ header: SwiftlyMusicCore.OwnHeader?, account: String, changed: @escaping @MainActor () -> Void) {
        let session = AppCore.shared.session
        var remove: (@MainActor () -> Void)?
        if let header {
            remove = { Self.remove(header, account: account); changed() }
        }
        WideSettingsQuestions.shared.header = WideSettingsQuestions.Header(name: header?.name, save: { name, value in
            guard let value = value ?? header?.value else { return }
            var all = session.ownHeaders(account: account)
            // The same name twice never goes out: the new value takes the old one's place.
            let place = all.firstIndex { same($0.name, header?.name ?? name) } ?? all.endIndex
            all.removeAll { same($0.name, name) || same($0.name, header?.name ?? name) }
            all.insert(SwiftlyMusicCore.OwnHeader(name: name, value: value), at: min(place, all.endIndex))
            store(all, account)
            changed()
        }, remove: remove)
    }

    static func remove(_ header: SwiftlyMusicCore.OwnHeader, account: String) {
        store(AppCore.shared.session.ownHeaders(account: account).filter { $0.name != header.name }, account)
    }

    private static func same(_ a: String, _ b: String) -> Bool { a.lowercased() == b.lowercased() }

    private static func store(_ new: [SwiftlyMusicCore.OwnHeader], _ account: String) {
        // Through the same gate as everywhere: what may not go out is not kept either.
        let clean = OwnHeaders.cleaned(new.map { JellyfinKit.OwnHeader(name: $0.name, value: $0.value) })
        AppCore.shared.session.setOwnHeaders(clean.map { SwiftlyMusicCore.OwnHeader(name: $0.name, value: $0.value) }, account: account)
    }
}
