import Observation
import SwiftlyMusicCore

/// **Signing in again after the server refused the stored sign-in**: name and server are known, only the password is missing.
/// The server is asked in the background as soon as the page opens; a password sent before it answered waits for it.
@MainActor
@Observable
final class SignInAgainRun {
    let model: SignInModel
    let account: AccountRow
    var password = ""
    /// The password was sent and waits for the server's answer to the address.
    private var waits = false

    init(model: SignInModel, account: AccountRow) {
        self.model = model
        self.account = account
    }

    private var view: SignInView { model.view }
    /// The button's ring: only for what the listener asked for, not for the silent question at the start.
    var busy: Bool { waits || view.step == .signingIn }
    /// The way over another device, once the server said that it offers it.
    var quickConnectLabel: String? { view.step == .credentials ? view.quickConnectLabel : nil }

    func begin() {
        model.reset()
        ask()
    }

    func signIn() {
        guard !busy else { return }
        switch view.step {
        case .credentials: send()
        case .detecting: waits = true
        default:
            // The server did not answer before.
            waits = true
            ask()
        }
    }

    /// Call it when the model's step or error changes.
    func moved() {
        guard waits else { return }
        switch view.step {
        case .credentials:
            waits = false
            send()
        case .address where view.error != nil: waits = false
        case .moved, .quickConnect: waits = false
        default: break
        }
    }

    private func ask() {
        // Header values are credentials: they go to the core and nowhere else.
        model.submitAddress(account.serverAddress, headers: AppCore.shared.session.ownHeaders(account: account.key))
    }

    private func send() { model.submitCredentials(name: account.userName, password: password) }
}
