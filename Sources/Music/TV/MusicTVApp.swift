import SwiftUI
import SwiftlyDesign
import SwiftlyMusicCore

/// **Swiftly Music for Apple TV.** Start and sign-in, the sound and the remote; the pages begin in `MusicTVHome`.
/// Core, audio, Now Playing and colours are Music's shared files, the look is the Player's on Apple TV (`Sources/tvOS/Style.swift`).
@main
struct MusicTVApp: App {
    @Environment(\.scenePhase) private var scenePhase

    init() {
        SwiftlyDesign.registerFonts()
        CoverTintFeeder.shared.install()
        // Before the first frame: with it later the page stood without its look, Winter's snow above all, for a moment.
        MusicLookFollow.now()
    }

    var body: some Scene {
        WindowGroup {
            MusicTVRoot()
                .preferredColorScheme(.dark)
                .task {
                    AppCore.shared.startLoops()
                    SupportModel.shared.start()
                    #if DEBUG
                    await MusicTVProof.signIn(AppCore.shared.session)
                    #endif
                }
        }
        .onChange(of: scenePhase) { _, phase in
            let session = AppCore.shared.session
            switch phase {
            case .active:
                session.start.sceneDidEnterForeground()
                MusicLookFollow.now()
                session.sceneChanged(front: true)
            case .background:
                session.start.sceneDidLeaveForeground()
                session.sceneChanged(front: false)
            default: break
            }
        }
    }
}

/// The sign-in without an account, else the places. Play/Pause on the remote works everywhere in the app, or does what the
/// focused place gave it (`MusicTVPlayKey`); outside of the app the
/// same buttons arrive through `NowPlayingHost`.
struct MusicTVRoot: View {
    private let session = AppCore.shared.session
    private let playing = AppCore.shared.nowPlaying
    /// "Wer hört?" stands over Start; decided once per launch, or once the accounts are read after a launch before the first unlock.
    @State private var asks = MusicTVWho.opensAtLaunch()

    var body: some View {
        ZStack {
            Theme.reason.ignoresSafeArea()
            if session.isSignedIn, !session.signInExpired {
                MusicTVHome(session: session, playing: playing)
                    .disabled(asks)   // the remote stays with the question
                if asks { MusicTVWho(session: session) { withAnimation(Theme.reveal) { asks = false } }.transition(.opacity) }
            } else {
                StoredAccountsGate(session: session) { MusicTVSignIn(session: session) }
            }
        }
        .onPlayPauseCommand {
            if let action = MusicTVPlayKey.shared.action { action() } else { playing.source?.togglePlay() }
        }
        .modifier(ForgetsStartAtSignOut(accounts: session.accounts.rows))
        .modifier(MusicTVShelfFill(session: session))
        .onOpenURL { MusicTVShelfPress.shared.take($0) }
        .onChange(of: session.accountsUnreadable) { _, unreadable in
            if !unreadable, AskWhoListens.asksAfterUnlock() { asks = true }
        }
    }
}
