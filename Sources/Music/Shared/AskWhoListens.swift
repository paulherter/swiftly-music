import Foundation
import SwiftUI
import SwiftlyMusicCore

/// Whether the question comes: the Player's rule (`AskAtLaunchRule`) and key. On until "Nicht mehr fragen"; the same name on two
/// servers is one person.
enum AskWhoListens {
    static let key = "askProfileAtLaunch"

    static func asks(_ accounts: [AccountRow], defaults: UserDefaults = .standard) -> Bool {
        let on = defaults.object(forKey: key) == nil || defaults.bool(forKey: key)
        let people = Set(accounts.map { $0.userName.trimmingCharacters(in: .whitespaces).lowercased() })
        return on && people.count > 1 && accounts.contains(where: \.active)
    }

    /// The question after a launch before the first unlock: the first frame knew no accounts, so it is decided once they are
    /// read. Not after a sign-in by hand, and not over music that plays; a kept queue at rest is no reason to skip it.
    @MainActor static func asksAfterUnlock() -> Bool {
        let session = AppCore.shared.session
        return session.accountsCameLate && AppCore.shared.nowPlaying.source?.isPlaying != true && asks(session.accounts.rows)
    }
}

extension AccountRow {
    /// The server's address: an account's key is "address|user".
    var serverAddress: String { String(key.prefix { $0 != "|" }) }
    var picture: URL? { imageUrl.flatMap(URL.init(string:)) }
}

/// An account left this device: the covers kept for the ground behind the question go with it.
struct ForgetsStartAtSignOut: ViewModifier {
    let accounts: [AccountRow]

    static func left(_ old: [String], _ new: [String]) -> Bool { !Set(old).isSubset(of: new) }

    func body(content: Content) -> some View {
        content.onChange(of: accounts.map(\.key)) { old, new in if Self.left(old, new) { StartPictures.forget() } }
    }
}

/// The Player's trace of an account switch; Music keeps none.
enum AccountSwitchTransition {
    static func note(_ text: String) {}
}
