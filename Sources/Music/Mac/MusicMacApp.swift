#if targetEnvironment(macCatalyst)
import SwiftUI
import SwiftlyDesign
import SwiftlyMusicCore
import UIKit

/// **Swiftly Music on the Mac: the iPad app in a Mac window**, as the Player does it. The pages, the sidebar and the player are
/// the iPad's (`MusicRoot`); only the window, its scale and the menu bar are the Mac's, and those are the Player's own parts
/// (`Sources/Shared/MacWindow.swift`).
@main
struct MusicMacApp: App {
    @UIApplicationDelegateAdaptor(MusicMacDelegate.self) private var delegate

    init() {
        SwiftlyDesign.registerFonts()
        CoverTintFeeder.shared.install()
        CatalystTitleBar.hide()
        SwiftlyMacPush.groundStands = true   // `WideGroundView`
    }

    var body: some Scene {
        WindowGroup {
            MusicRoot()
                #if SWIFTLY_SHARE
                .musicScannedCodes()
                #endif
                .modifier(MacScale())
                .preferredColorScheme(.dark)
                .task {
                    AppCore.shared.startLoops()
                    MusicLookFollow.now()
                    #if DEBUG
                    if AudioProof.requested { await AudioProof.run() } else if AudioProof.watching { await AudioProof.runWatching() }
                    #endif
                }
        }
        .commands {
            // What a document app brings along means nothing here.
            CommandGroup(replacing: .textFormatting) {}
            CommandGroup(replacing: .help) {}
            CommandGroup(replacing: .newItem) {}
            CommandGroup(replacing: .saveItem) {}
            CommandGroup(replacing: .importExport) {}
            CommandGroup(replacing: .printItem) {}
            // The keys (Space, ⌘←, ⌘→) belong to the page (`MusicRoot.keyboardShortcuts`), a second owner would answer twice.
            CommandMenu("Wiedergabe") {
                Button("Wiedergabe oder Pause") { source?.togglePlay() }
                Button("Nächster Titel") { source?.next() }
                Button("Vorheriger Titel") { source?.previous() }
            }
        }
    }

    /// What plays, here or on another device; the same buttons as the mini player's.
    private var source: NowPlayingSource? { AppCore.shared.nowPlaying.source }
}

/// Esc closes one layer, and the system's empty menus are gone (as in the Player).
final class MusicMacDelegate: UIResponder, UIApplicationDelegate {
    @objc func swiftlyEscape() { EscapeLayers.shared.closeTop() }
    @objc func swiftlySettings() { NotificationCenter.default.post(name: .musicSettingsAsked, object: nil) }

    override func buildMenu(with builder: UIMenuBuilder) {
        super.buildMenu(with: builder)
        guard builder.system == .main else { return }
        let esc = UIKeyCommand(title: String(localized: "Schließen"), action: #selector(swiftlyEscape), input: UIKeyCommand.inputEscape)
        esc.wantsPriorityOverSystemBehavior = true
        builder.insertChild(UIMenu(title: "", options: .displayInline, children: [esc]), atEndOfMenu: .file)
        // Where every Mac app has it; the page's own hidden key stays on the iPad.
        let settings = UIKeyCommand(title: String(localized: "Einstellungen"), action: #selector(swiftlySettings), input: ",", modifierFlags: .command)
        builder.remove(menu: .preferences)
        builder.insertSibling(UIMenu(title: "", options: .displayInline, children: [settings]), afterMenu: .about)
        for id in [UIMenu.Identifier.help, .toolbar, .document, .newScene, .openRecent, .print, .share] { builder.remove(menu: id) }
    }
}
#endif
