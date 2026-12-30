import JellyfinKit
import SwiftlyDesign
import SwiftlyMusicCore
import SwiftUI

/// **The way around "Swiftly unterstützen" in Music**: from the page to the looks and back, home from the thank-you, and what a
/// purchase does to a look that waits for it. The purchase is `SupportModel`, shared with the Player.
@MainActor
@Observable
final class MusicSupport {
    static let shared = MusicSupport()

    /// The looks were asked for from the support page: the settings open on "Aussehen" and take the wish.
    private(set) var looksAsked = false
    /// "Zeig mir meine Startseite": counts the taps, the root closes everything and shows Start.
    private(set) var homeAsked = 0
    /// The look the last purchase switched on; the thank-you page stands on it.
    private(set) var kept: Look?
    @ObservationIgnored private var wanted: Look?

    private var support: SupportModel { .shared }

    /// There is a way to support here: the App Store, or in the Mac app outside of it a code for the phone.
    static var offered: Bool { SupportModel.sells || SupportModel.pairs }

    private init() {
        SupportModel.shared.onPurchase = { MusicSupport.shared.purchaseCompleted() }
    }

    /// Once per launch: the App Store's news, then the notice by the core's rules a minute later (`SupportPrompt`).
    func run(playerOpen: @escaping @MainActor () -> Bool) async {
        support.start()
        try? await Task.sleep(for: .seconds(60))
        guard !Task.isCancelled else { return }
        support.evaluate(isPlaying: playerOpen())
    }

    /// Opens the page. A look being tried on waits for the purchase.
    func open() {
        if LookStore.shared.isPreviewing { _ = LookStore.shared.keep() }
        kept = nil
        support.open()
    }

    /// "Look ausprobieren": the page goes first, two presentations at once would collide.
    func tryLook(_ look: Look?) {
        support.presented = false
        wanted = look
        Task {
            try? await Task.sleep(for: .seconds(Theme.motionReduced ? 0.1 : 0.45))
            looksAsked = true
        }
    }

    /// "Dein Look" in the profile: the settings go to "Aussehen".
    func openLooks() { wanted = nil; looksAsked = true }

    /// The settings stand on "Aussehen".
    func looksShown() {
        guard looksAsked else { return }
        looksAsked = false
        if let wanted { LookStore.shared.pick(wanted) }
        wanted = nil
    }

    func goHome() {
        support.presented = false
        homeAsked += 1
    }

    /// The page went away. A look still waiting is dropped, so a later purchase does not switch what nobody asked for.
    func closed() {
        support.closed()
        LookStore.shared.supportSheetClosed()
        #if SWIFTLY_SHARE
        ScannedCode.shared.supportClosed()
        #endif
    }

    private func purchaseCompleted() {
        guard let now = withAnimation(Theme.reveal, { LookStore.shared.purchaseCompleted() }) else { return kept = nil }
        kept = now.look
        let icon = now.palette.iconName
        Task { await LookIcon.apply(icon) }
    }
}

/// **The support page over what is in front.** The settings carry a host of their own: a page of the root's would not come up
/// over them. `active`: this host is the one in front.
struct MusicSupportHost: ViewModifier {
    let active: Bool
    @State private var room = CGSize.zero

    func body(content: Content) -> some View {
        let support = SupportModel.shared
        #if SWIFTLY_MUSIC_WIDE
        if WideMetric.desktop {
            content
                .onGeometryChange(for: CGSize.self) { $0.size } action: { room = $0 }
                .overlay {
                    ZStack {
                        if active, support.presented {
                            MusicSupportWindow(room: room) {
                                guard support.purchasing == nil else { return }
                                support.presented = false
                            }
                            .transition(WideWindowRise())
                            .onDisappear { MusicSupport.shared.closed() }
                        }
                    }
                    .animation(SwiftlyMotion.animation(.menu, reduceMotion: Theme.motionReduced, exit: !support.presented), value: support.presented)
                }
        } else {
            sheet(content, support)
        }
        #else
        sheet(content, support)
        #endif
    }

    private func sheet(_ content: Content, _ support: SupportModel) -> some View {
        content
            .onGeometryChange(for: CGSize.self) { $0.size } action: { room = $0 }
            .sheet(isPresented: Binding(get: { active && support.presented }, set: { if active { support.presented = $0 } }),
                   onDismiss: { MusicSupport.shared.closed() }) {
                MusicSupportPage(room: room, close: { support.presented = false }).preferredColorScheme(.dark)
            }
    }
}

#if SWIFTLY_MUSIC_WIDE
/// The Mac's form: a window over the app, dressed like the settings. In a small app window the page takes its upright form.
private struct MusicSupportWindow: View {
    let room: CGSize
    let close: () -> Void
    @Environment(\.windowRisen) private var risen
    @Environment(\.accessibilityReduceMotion) private var reduceMotion

    private var size: CGSize {
        if SwiftlySupportPageMetric.isWindow(in: room) { return SwiftlySupportPageMetric.window }
        return CGSize(width: min(440, room.width - 2 * SwiftlyWindowMetric.margin), height: min(700, room.height - 2 * SwiftlyWindowMetric.margin))
    }

    var body: some View {
        let shape = RoundedRectangle(cornerRadius: SwiftlyWindowMetric.radius, style: .continuous)
        ZStack {
            SwiftlyWindowMetric.scrim.color
                .contentShape(Rectangle())
                .onTapGesture(perform: close)
                .accessibilityHidden(true)
            MusicSupportPage(room: room, framed: false, close: close)
                .frame(width: size.width, height: size.height)
                .background(Theme.reason)
                .clipShape(shape)
                .overlay { shape.strokeBorder(PlayerInk.white.opacity(0.12), lineWidth: SwiftlyTokens.Size.edgeHairline).allowsHitTesting(false) }   // token-lint: allow edge of the window
                .contentShape(shape)
                .scaleEffect(risen || reduceMotion ? 1 : SwiftlyWindowMetric.enterScale)
                .accessibilityElement(children: .contain)
                .accessibilityAddTraits(.isModal)
        }
        .ignoresSafeArea()
    }
}
#endif

/// The hint on Start: free, supporting is a choice. When it may come is the core's rule; the drawing is the package's.
struct MusicSupportHint: View {
    /// The least page width for the one-line form; an upright iPad is narrower and stacks it like the phone.
    static let lineWidth: CGFloat = 700

    let wide: Bool
    let margin: CGFloat

    var body: some View {
        if SupportModel.shared.cardVisible {
            SwiftlySupportHint(title: Text("Swiftly ist kostenlos"),
                               text: Text("Wenn es dir gefällt, kannst du es freiwillig unterstützen."),
                               button: Text("Unterstützen"), icons: SupportLooks.fan,
                               closeGlyph: Image(icon: "xmark", size: 14), closeLabel: Text("Ausblenden"), wide: wide,
                               open: { MusicSupport.shared.open() },
                               close: { withAnimation(Theme.reveal) { SupportModel.shared.closeCard() } })
                .musicParts()
                .padding(.horizontal, margin)
                .padding(.bottom, StartMetric.gapBetweenRails)
                .transition(Theme.motionReduced ? .opacity : .opacity.combined(with: .scale(scale: 0.985)))
        }
    }
}

/// The row in the profile: "Swiftly unterstützen", for somebody who supports "Dein Look" with the way to the looks (as the Player).
struct MusicSupportGroup: View {
    /// The Mac's settings window: a plain row with a button.
    var window = false

    var body: some View {
        if SupportModel.shared.isSupporter {
            let look = LookStore.shared.palette.look
            SettingGroup {
                if window {
                    SwiftlyRow(.action, title: Text("Dein Look"), value: look.name, action: { MusicSupport.shared.openLooks() })
                        .inWindow(.button(Text("Ändern")))
                } else {
                    Button { MusicSupport.shared.openLooks() } label: {
                        SwiftlyYourLookRow(tile: SwiftlyLookCard(look: look, size: 44), title: Text("Dein Look"), name: look.name,
                                           chevron: Image(icon: "chevron.right", size: Theme.chevronSize))
                            .musicParts()
                    }
                    .buttonStyle(Theme.PressRow())
                    .accessibilityIdentifier("your-look")
                }
            }
        } else if MusicSupport.offered {
            SettingGroup { MusicSupportEntry() }
        }
    }
}

/// "Swiftly unterstützen" in the profile and under the looks; not there for somebody who supports already.
struct MusicSupportEntry: View {
    var body: some View {
        if MusicSupport.offered, !SupportModel.shared.isSupporter {
            Button { MusicSupport.shared.open() } label: {
                SwiftlySupportRow(title: Text("Swiftly unterstützen"), text: Text("Looks als Dankeschön"), icons: SupportLooks.fan,
                                  chevron: Image(icon: "chevron.right", size: Theme.chevronSize))
                    .musicParts()
            }
            .buttonStyle(Theme.PressRow())
            .accessibilityIdentifier("support-entry")
        }
    }
}
