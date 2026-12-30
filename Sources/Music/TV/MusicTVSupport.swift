import JellyfinKit
import StoreKit
import SwiftlyDesign
import SwiftUI

/// **"Hilf Swiftly zu wachsen" in Music on Apple TV**: the Player's page (`TVSupportGrowView`) with Music's name, icons and
/// plans. A press on a plan asks the App Store, whose dialog is the confirmation. Back closes, not while a purchase runs.
/// "Look ausprobieren" shows the looks in the same cover, Back from there returns to the page.
struct MusicTVSupportPage: View {
    /// The looks page opened this one and goes on with the look being tried on; from the profile nothing else would end it.
    var overLooks = false
    /// "Zeig mir meine Startseite" on the thank-you.
    let home: () -> Void
    let close: () -> Void

    @Environment(\.purchase) private var purchase
    private let looks: [Look]
    /// The remote leafs through looks on the looks page; here the app's own stands still.
    @State private var wheel: SwiftlyLookWheelState
    @State private var tries = false
    /// The look the purchase switched on; the thank-you stands on it.
    @State private var kept: Look?

    private var support: SupportModel { .shared }
    private var busy: Bool { support.purchasing != nil }
    private var name: String? { AppCore.shared.session.accounts.rows.first(where: \.active)?.userName }

    init(overLooks: Bool = false, home: @escaping () -> Void, close: @escaping () -> Void) {
        self.overLooks = overLooks
        self.home = home
        self.close = close
        let looks = SupportLooks.page()
        self.looks = looks
        _wheel = State(initialValue: SwiftlyLookWheelState(count: looks.count, start: looks.firstIndex(of: .original) ?? 0))
    }

    var body: some View {
        ZStack {
            if tries {
                MusicTVLooks(toSupport: back, close: back).transition(.opacity)
            } else {
                page.transition(.opacity)
            }
        }
        .animation(Theme.reveal, value: tries)
        .onAppear { support.onPurchase = purchased }
        .onDisappear {
            support.closed()
            LookStore.shared.supportSheetClosed()
            if !overLooks { LookStore.shared.leaveLooks() }
        }
        .onExitCommand {
            if tries { back() } else if !busy { close() }
        }
    }

    private var page: some View {
        let shown = looks.map(SupportLooks.part), words = SupportLooks.words(name: name)
        return SwiftlySupportStage(window: true, looks: shown, wheel: wheel, done: support.showsDone) {
            SwiftlySupportTVOffer(icons: SupportLooks.fan, look: shown[wheel.chosen], words: words, plans: SupportLooks.plans(support),
                                  tips: SupportLooks.tips(support), status: busy ? String(localized: "Warte auf den App Store") : support.notice?.text,
                                  locked: busy, failed: support.pricesUnavailable,
                                  act: SwiftlySupportActions(tryLook: { _ in tries = true }, leafed: {}, picked: {},
                                                             retry: { Task { await support.loadProducts(retry: true) } },
                                                             restore: { Task { await support.restore() } }, terms: {}, privacy: {})) { buy($0) }
        } thanks: {
            SwiftlySupportThanks(window: true, looks: shown, chosen: kept.flatMap { looks.firstIndex(of: $0) } ?? wheel.chosen,
                                 ticket: SupportLooks.ticket(support, name: name), title: support.showsThanks ? words.thanks : words.already, text: support.isSupporter ? words.thanksText : words.text) {
                SwiftlySupportTVButton(words.home, action: home)
                SwiftlySupportTVButton(words.done, action: close)
            }
            .focusSection()
        }
        .appParts()
        .ignoresSafeArea()
        .tint(Theme.accent)
        .task { await support.loadProducts() }
    }

    /// From the looks back to the page: a look being tried on waits for the purchase.
    private func back() {
        if LookStore.shared.isPreviewing { _ = LookStore.shared.keep() }
        tries = false
    }

    private func buy(_ choice: SupportChoice) {
        guard !busy else { return }
        Task { await support.buy(choice, with: { try await purchase($0) }) }
    }

    /// A look being tried on stays worn.
    private func purchased() {
        guard let now = withAnimation(Theme.reveal, { LookStore.shared.purchaseCompleted() }) else { return kept = nil }
        kept = now.look
        let icon = now.palette.iconName
        Task { await LookIcon.apply(icon) }
    }
}

/// The row that leads to the page, as in the Player: the icons in a fan, the line, what one gets for it. For a supporter it is
/// "Dein Look" with the look's name.
struct MusicTVSupportRow: View {
    let open: () -> Void

    var body: some View {
        let supporter = SupportModel.shared.isSupporter
        SwiftlyRow(.navigation, mark: SwiftlyIconFan(icons: SupportLooks.fan, place: .centred),
                   markWidth: SwiftlyIconFanMetric.room(.centred, wide: false).width,
                   title: Text(supporter ? "Dein Look" : "Swiftly unterstützen"),
                   under: Text(verbatim: supporter ? LookStore.shared.palette.look.name : String(localized: "Looks als Dankeschön")), action: open)
    }
}
