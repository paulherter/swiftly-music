import SwiftUI
import SwiftlyDesign
import SwiftlyMusicCore

/// **The sign-in only when nobody is signed in.** While the stored accounts cannot be read (`MusicSession.accountsUnreadable`)
/// the bare ground stands, as at every launch; after a few seconds in front the reason with "Erneut versuchen" and the way to
/// a new sign-in, worded as in the Player.
struct StoredAccountsGate<SignIn: View>: View {
    let session: MusicSession
    @ViewBuilder let signIn: () -> SignIn
    @Environment(\.scenePhase) private var scenePhase
    @State private var failed = false
    @State private var gaveUp = false
    @State private var tries = 0

    private struct Wait: Equatable { let front: Bool, tries: Int }

    private static var symbol: Image {
        #if os(tvOS)
        Image(icon: "lock")
        #else
        Image(icon: "lock", size: 28)   // token-lint: allow status glyph, as PageMessage
        #endif
    }

    var body: some View {
        if !session.accountsUnreadable || gaveUp {
            signIn()
        } else {
            ZStack {
                Theme.reason.ignoresSafeArea()
                if failed {
                    // As the app's other status pages (`StartMessage`, `MusicTVStatus`).
                    SwiftlyStatusPage(.error, placement: .page, symbol: Self.symbol,
                                      title: Text("Deine Anmeldung lässt sich gerade nicht lesen."), text: Text("Versuch es gleich nochmal."),
                                      primary: SwiftlyStatusAction(Text("Erneut versuchen")) { session.readStoredAccountsNow(); tries += 1 },
                                      quiet: SwiftlyStatusAction(Text("Neu anmelden")) { gaveUp = true }, look: MusicPartsA.statusLook)
                }
            }
            .task(id: Wait(front: scenePhase != .background, tries: tries)) {
                failed = false
                guard scenePhase != .background else { return }
                do { try await Task.sleep(for: .seconds(tries == 0 ? 5 : 1)) } catch { return }
                failed = true
            }
        }
    }
}
