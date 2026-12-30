import JellyfinKit
import StoreKit
import SwiftlyDesign
import SwiftUI

/// **"Hilf Swiftly zu wachsen" in Music**: the Player's page (`SupportGrowPage`), a sheet on the iPhone, a window on Mac and
/// iPad, and its thank-you. Drawing, looks, words and prices are shared; nothing is preselected and closing is always there.
struct MusicSupportPage: View {
    /// The room of the app's window: enough of it, and the page is a window over the app instead of a sheet.
    let room: CGSize
    /// The sheet's own frame and handle; the Mac's window brings its frame along.
    private let framed: Bool
    private let close: () -> Void

    @Environment(\.openURL) private var openURL
    @Environment(\.purchase) private var purchase
    @State private var chosen: SupportChoice?
    @State private var looks: [Look]
    @State private var shown: [SwiftlySupportLook]
    @State private var wheel: SwiftlyLookWheelState

    private var support: SupportModel { .shared }
    private var way: MusicSupport { .shared }
    private var window: Bool { SwiftlySupportPageMetric.isWindow(in: room) }
    private var name: String? { AppCore.shared.session.accounts.rows.first(where: \.active)?.userName }

    init(room: CGSize, framed: Bool = true, close: @escaping () -> Void) {
        self.room = room
        self.framed = framed
        self.close = close
        let looks = SupportLooks.page()
        _looks = State(initialValue: looks)
        _shown = State(initialValue: looks.map(SupportLooks.part))
        // The page opens on the app's own icon, or on the look being tried on.
        let tried = LookStore.shared.selection.look
        let first = looks.firstIndex(of: tried) ?? looks.firstIndex(of: .original) ?? 0
        _wheel = State(initialValue: SwiftlyLookWheelState(count: looks.count, start: first))
    }

    var body: some View {
        SwiftlySupportStage(window: window, looks: shown, wheel: wheel, done: support.showsDone) {
            offer
        } thanks: {
            thanks
        }
        .musicParts()
        .overlay(alignment: .topTrailing) {
            SwiftlyButton("Schließen", symbol: "xmark", symbolSize: 12, style: .icon(area: Theme.scrimButton, size: .compact)) { close() }
                .disabled(support.purchasing != nil)
                .swiftlyEscapeLayer { if support.purchasing == nil { close() } }
                .padding(SwiftlyTokens.Spacing.xs)
                .padding(.trailing, SwiftlyTokens.Spacing.sm)
                .padding(.top, SwiftlyTokens.Spacing.xs)
        }
        .modifier(MusicSupportFrame(framed: framed, size: window ? SwiftlySupportPageMetric.window : SwiftlySupportPageMetric.isSheet(in: room) ? SwiftlySupportPageMetric.sheet : nil))
        // A running purchase finishes on the page, not behind it.
        .interactiveDismissDisabled(support.purchasing != nil)
        .presentationBackground(Theme.reason)
        .task { await support.loadProducts() }
        #if SWIFTLY_SHARE && SWIFTLY_DIRECT && targetEnvironment(macCatalyst)
        .onAppear { if !support.showsDone { ReceiveRun.shared.start() } }
        .onDisappear { ReceiveRun.shared.close() }
        #endif
        .onChange(of: support.showsThanks) { _, on in if on { Theme.jerk(.medium) } }
    }

    @ViewBuilder private var offer: some View {
        #if SWIFTLY_SHARE && SWIFTLY_DIRECT && targetEnvironment(macCatalyst)
        SwiftlySupportCodeOffer(window: window, looks: shown, wheel: wheel, words: SupportLooks.words(name: name),
                                scan: ShareWords.scan, state: ReceiveRun.shared.shown, act: actions)
        #else
        plansOffer
        #endif
    }

    private var actions: SwiftlySupportActions {
        SwiftlySupportActions(tryLook: { id in way.tryLook(looks.first { $0.id == id }) },
                              leafed: { Theme.jerk(.lightweight) }, picked: { Theme.jerk(.lightweight) },
                              retry: retry, restore: { Task { await support.restore() } },
                              terms: { openURL(SupportLinks.termsURL) },
                              privacy: { openURL(SupportLinks.privacyURL) })
    }

    private func retry() {
        #if SWIFTLY_SHARE && SWIFTLY_DIRECT && targetEnvironment(macCatalyst)
        ReceiveRun.shared.start()
        #endif
        Task { await support.loadProducts(retry: true) }
    }

    private var plansOffer: some View {
        SwiftlySupportOffer(window: window, looks: shown, wheel: wheel, words: SupportLooks.words(name: name),
                            plans: SupportLooks.plans(support), tips: SupportLooks.tips(support), chosen: $chosen, locked: support.purchasing != nil,
                            failed: support.pricesUnavailable, notice: support.notice?.text,
                            icon: { Image(icon: $0, size: $1) },
                            act: actions) {
            Button {
                guard let chosen, support.purchasing == nil else { return }
                Theme.jerk(.medium)
                Task { await support.buy(chosen, with: { try await purchase($0) }) }
            } label: {
                buyLabel
            }
            .buttonStyle(.primary(lockedArea: Theme.raised, size: .large))
            .disabled(chosen == nil || support.purchasing != nil || !support.pricesReady)
            .accessibilityAddTraits(support.purchasing != nil ? .updatesFrequently : [])
            .accessibilityIdentifier("support-buy")
        }
    }

    @ViewBuilder private var buyLabel: some View {
        if support.purchasing != nil {
            HStack(spacing: SwiftlyPlanMetric.waitGap) {
                Text("Warte auf den App Store")
                SwiftlyWaitingDots(reduced: Theme.motionReduced)
            }
        } else {
            switch chosen {
            case .monthly: Text("Für \(support.price(.monthly) ?? "") im Monat unterstützen")
            case .yearly: Text("Für \(support.price(.yearly) ?? "") im Jahr unterstützen")
            case .lifetime: Text(String(format: SupportCopy.supportWithPrice.localized, support.price(.lifetime) ?? ""))
            // Music sells no tips.
            case .tip, .none: Text("Wähl eine Option")
            }
        }
    }

    private var thanks: some View {
        let place = way.kept.flatMap { looks.firstIndex(of: $0) } ?? wheel.chosen
        let words = SupportLooks.words(name: name)
        return SwiftlySupportThanks(window: window, looks: shown, chosen: place, ticket: SupportLooks.ticket(support, name: name),
                                    title: support.showsThanks ? words.thanks : words.already,
                                    text: support.isSupporter ? words.thanksText : words.text) {
            Button { way.goHome() } label: { Text(verbatim: words.home) }
                .buttonStyle(.primary(lockedArea: Theme.raised, size: .large))
            Button { close() } label: { Text(verbatim: words.done) }
                .buttonStyle(.secondary(size: .large))
        }
    }
}

/// A sheet on the phone; on an iPad a window of its own size, upright or wide.
private struct MusicSupportFrame: ViewModifier {
    let framed: Bool
    /// The page's own size on an iPad; none on a phone, where it is a full sheet.
    let size: CGSize?

    func body(content: Content) -> some View {
        if !framed {
            content
        } else if let size {
            // The iPad gives the window a little more height than asked for; the page fills it.
            content
                .frame(minWidth: size.width, idealWidth: size.width, maxWidth: .infinity,
                       minHeight: size.height, idealHeight: size.height, maxHeight: .infinity)
                .presentationSizing(.fitted)
                .presentationDragIndicator(.hidden)
                .presentationCornerRadius(SwiftlyCorner.area)
        } else {
            content
                .presentationDetents([.large])
                .presentationDragIndicator(.visible)
                .presentationCornerRadius(Theme.cornerSheet)
        }
    }
}
