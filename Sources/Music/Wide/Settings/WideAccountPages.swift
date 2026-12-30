import SwiftlyDesign
import SwiftlyMusicCore
import SwiftUI

/// "Konto": the people of this device, the question at launch, what can be added, and signing out.
struct WideAccountPage: View {
    private let session = AppCore.shared.session
    @AppStorage(AskWhoListens.key) private var askAtLaunch = true
    /// Quick Connect for another device; the row stands only where the server offers it.
    @State private var approval = AppCore.shared.session.deviceApprovalModel()
    private var rows: [AccountRow] { session.accounts.rows }
    private var active: AccountRow? { rows.first(where: \.active) }

    var body: some View {
        WideSettingsFrame(title: String(localized: "Konto")) {
            SettingGroup(title: "Konten") {
                WideAccountSwitcher()
            }
            // Only with somebody to choose from.
            if rows.count > 1 {
                SettingGroup {
                    SwiftlyRow(.toggle, symbol: "person.2", title: Text("Beim Start fragen, wer hört"), isOn: $askAtLaunch)
                }
            }
            SettingGroup(title: "Hinzufügen") {
                WideDeeperRow(page: .addAccount, symbol: "plus", title: Text("Konto hinzufügen"))
                WideDeeperRow(page: .addServer, symbol: "externaldrive.connected.to.line.below", title: Text("Server hinzufügen"))
                if approval.view.offered {
                    WideDeeperRow(page: .quickConnect, symbol: "key", title: Text(verbatim: approval.view.title))
                }
            }
            SettingGroup {
                SwiftlyRow(.navigation, symbol: "rectangle.portrait.and.arrow.right", title: Text("Abmelden"), action: { WideSettingsQuestions.shared.askSignOut() })
            }
        }
        .task { await approval.observe() }
        .task(id: active?.key) { approval.load() }
    }
}

/// "Konto hinzufügen" and "Server hinzufügen": the sign-in's own pages inside the column.
struct WideAddAccountPage: View {
    /// Another person on the server in use.
    let knownServer: Bool
    private let session = AppCore.shared.session
    /// The account whose server is asked; it stays the same when the new one becomes active.
    @State private var asked = AppCore.shared.session.accounts.rows.first(where: \.active)

    var body: some View {
        AddAccountScreen(model: session.signIn, address: knownServer ? asked?.serverAddress ?? "" : "", asks: knownServer ? asked : nil)
            .environment(\.signInColumn, SignInColumn(title: knownServer ? String(localized: "Konto hinzufügen") : String(localized: "Server hinzufügen"),
                                                      knownServer: knownServer && asked != nil, top: WideMetric.signInTop))
    }
}

/// "Quick Connect": the code another device shows.
struct WideQuickConnectPage: View {
    @State private var model = AppCore.shared.session.deviceApprovalModel()
    @Environment(\.dismiss) private var back

    var body: some View {
        SignInForm(back: { back() }) {
            QuickConnectEntry(model: model, centred: true)
        } dock: {
            EmptyView()
        }
        .environment(\.signInColumn, SignInColumn(title: model.view.title, top: WideMetric.signInTop))
        .musicOwnHeader()
    }
}

/// The people of this device; a tap on another one changes to them.
struct WideAccountSwitcher: View {
    private let session = AppCore.shared.session
    private var rows: [AccountRow] { session.accounts.rows }
    private var active: AccountRow? { rows.first(where: \.active) }

    var body: some View {
        SwiftlySwitcher(.list,
                        people: rows.map { row in
                            SwiftlySwitcherPerson(id: row.key, name: row.userName, under: "\(row.service.brandName) · \(row.serverName)",
                                                  image: row.imageUrl.flatMap(URL.init(string:)), active: row.active)
                        },
                        checkGlyph: Image(icon: "checkmark", size: Theme.rowSymbolSize), accent: Theme.accent, line: Theme.line,
                        pick: { key in
                            guard key != active?.key else { return }
                            SwiftlyHaptics.select()
                            session.switchTo(account: key)
                        })
            .appParts()
    }
}
