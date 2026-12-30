import SwiftUI
import class JellyfinKit.LogRing
import SwiftlyDesign
import SwiftlyMusicCore

#if !targetEnvironment(macCatalyst)   // the Mac window has its own: Sources/Music/Mac/MusicMacApp.swift
@main
struct MusicApp: App {
    init() {
        SwiftlyDesign.registerFonts()
        CoverTintFeeder.shared.install()
        // Back from the background: no recognizer may stay half-way, or no list scrolls any more (as in the Player).
        SwiftlyGestureRescue.log = { LogRing.shared.append($0) }
        NotificationCenter.default.addObserver(forName: UIApplication.didBecomeActiveNotification, object: nil, queue: .main) { _ in
            MainActor.assumeIsolated { SwiftlyGestureRescue.rescue(reason: "wieder aktiv") }
        }
        #if DEBUG
        // `-MusicTouchTrace 1`: every touch with the view and the recognizers that got it, on the console.
        if UserDefaults.standard.bool(forKey: "MusicTouchTrace") {
            SwiftlyTouchTrace.sink = { print("[music-touch]", $0); fflush(stdout) }
        }
        #endif
        if UIDevice.current.userInterfaceIdiom == .pad { SwiftlyMacPush.installOnPad() }   // `WideGroundView`
    }

    @ViewBuilder private var root: some View {
        #if DEBUG
        if let kind = BlattHarness.requested { BlattHarness(kind: kind) } else { MusicRoot() }
        #else
        MusicRoot()
        #endif
    }

    var body: some Scene {
        WindowGroup {
            root
                #if SWIFTLY_SHARE
                .musicScannedCodes()
                #endif
                // The whole app is dark; the plist sets the same for system UI.
                .preferredColorScheme(.dark)
                // The host loops of the core (accounts, network, the Start and sign-in models) and the player's
                // loops with the source of the mini player and the sheet; CarPlay starts the same ones.
                .task {
                    AppCore.shared.startLoops()
                    MusicLookFollow.now()
                }
                #if DEBUG
                .task { CarBrowseHost.runHeadlessIfAsked() }
                .task { await ListScroll.runIfRequested() }
                .task { await SoftShadowCheck.runIfRequested() }
                .task { await IdleProbe.runIfRequested() }
                .task {
                    if AudioProof.requested { await AudioProof.run() } else if AudioProof.watching { await AudioProof.runWatching() }
                }
                #endif
        }
        // Without this line iOS does not wait for the app when songs were loaded while it slept: a playlist would stop after
        // the songs already handed over. The core hears of the finished songs and asks for the next ones.
        .backgroundTask(.urlSession(SmartDownloadsModel.backgroundSessionId)) {
            await AppCore.shared.startLoops()
            // Returning tells iOS that the app may sleep again.
            await AppCore.shared.session.smartDownloads.settled()
        }
    }
}
#endif
