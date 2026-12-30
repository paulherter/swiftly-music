import SwiftUI
import SwiftlyDesign
import SwiftlyMusicCore

// **"Wer hört?" at a cold start**, the Player's "Wer schaut?" (`WhoWatchesCover.swift`, `LaunchWhoScreen`) on Music's session: the
// same ground, switcher, springs and flight to the header's circle; one page per server.

/// Asks once per process, in the first frame; never when music already plays (CarPlay started the app). After a launch before
/// the first unlock nobody is known in the first frame: then it asks as soon as the accounts are read.
struct WhoListensAtLaunch: ViewModifier {
    @State private var opened = WhoListensAtLaunch.decide()
    @MainActor private static var decided = false

    @MainActor private static func decide() -> Bool {
        guard !decided else { return false }
        decided = true
        guard AppCore.shared.nowPlaying.source == nil, AskWhoListens.asks(AppCore.shared.session.accounts.rows) else { return false }
        LaunchEntrance.shared.begin()
        return true
    }

    func body(content: Content) -> some View {
        content
            .onChange(of: AppCore.shared.session.accountsUnreadable) { _, unreadable in
                guard !unreadable, !opened, AskWhoListens.asksAfterUnlock() else { return }
                LaunchEntrance.shared.begin()
                opened = true
            }
            // No accessibility modifier on `content`: `.accessibilityHidden(false)` made the root one element over every page and
            // sheet (the seek bar and "Abbrechen" were not hittable). The question is modal itself, so VoiceOver stays in it.
            .overlay {
                if opened {
                    WhoListensScreen(close: {
                        LaunchEntrance.shared.release(after: 0.05)
                        withAnimation(SwiftlyMotion.sheetExit) { opened = false }
                    }, finish: {
                        var plain = Transaction()
                        plain.disablesAnimations = true
                        withTransaction(plain) { opened = false }
                    })
                    .transition(.opacity)
                }
            }
    }
}

private struct WhoListensScreen: View {
    /// Leaving without a choice.
    let close: () -> Void
    /// Every part is gone.
    let finish: () -> Void

    @State private var page = ""
    @State private var picked: String?
    @State private var stage = ColdStartStage.entering
    @State private var entered = false
    @State private var flying: Flight?
    @State private var progress = CGFloat.zero
    @State private var faces: [String: CGRect] = [:]
    @State private var flow: Task<Void, Never>?
    @Environment(\.accessibilityReduceMotion) private var systemReduce
    @Environment(\.horizontalSizeClass) private var sizeClass
    /// iPad and Mac: larger pictures side by side; the choice fades into Start instead of flying to the header.
    private var wide: Bool { SignInWide.on(sizeClass) }

    private let session = AppCore.shared.session
    private var reduce: Bool { Theme.motionReduced || systemReduce }
    private var out: Bool { picked != nil }
    /// The accounts as they stood when the question came: a switch must not reorder the people under the finger.
    @State private var accounts: [AccountRow]

    private struct Flight {
        let name: String
        let picture: Image?
        let from: CGRect
        let to: CGRect
    }

    private struct Server: Identifiable {
        let id: String
        let name: String
        var people: [AccountRow]
    }

    init(close: @escaping () -> Void, finish: @escaping () -> Void) {
        self.close = close
        self.finish = finish
        let rows = AppCore.shared.session.accounts.rows
        _accounts = State(initialValue: rows)
        _page = State(initialValue: rows.first(where: \.active)?.serverAddress ?? rows.first?.serverAddress ?? "")
        // The faces stand in the first frame.
        ImageCache.shared.hydrateProfilePictures(rows.compactMap(\.picture), edge: 480)   // token-lint: allow pixels of the stored picture
    }

    private var servers: [Server] {
        accounts.reduce(into: []) { all, account in
            if let at = all.firstIndex(where: { $0.id == account.serverAddress }) { all[at].people.append(account) }
            else { all.append(Server(id: account.serverAddress, name: account.serverName, people: [account])) }
        }
    }

    var body: some View {
        let servers = servers
        ZStack {
            VStack(spacing: 0) {
                Spacer(minLength: SwiftlyPartSpacing.WhoWatches.coverGap)
                Group {
                    Text("Wer hört?")
                        .font(.app(size: SwiftlyTokens.TypeScale.titleLarge.size, weight: .bold))
                        .foregroundStyle(Theme.font)
                        .accessibilityAddTraits(.isHeader)
                    Text(verbatim: servers.first { $0.id == page }?.name ?? "")
                        .font(.app(size: SwiftlyTokens.TypeScale.captionDefault.size))
                        .foregroundStyle(SwiftlyTokens.Colors.textTertiary.color)
                        .lineLimit(1)
                        .truncationMode(.middle)
                        .contentTransition(.opacity)
                        .animation(SwiftlyMotion.resolve(SwiftlyMotion.quick, reduceMotion: reduce), value: page)
                        .padding(.top, SwiftlyTokens.Spacing.xs)
                        .padding(.horizontal, SwiftlyTokens.Spacing.page)
                }
                .modifier(Leaves(out: out, reduce: reduce))
                .modifier(Enters(entered: entered, reduce: reduce, delay: LaunchTiming.enterTitleDelay))
                // Many people on a small phone scroll; the button stays in reach.
                ViewThatFits(in: .vertical) {
                    people(servers)
                    ScrollView { people(servers) }.scrollBounceBehavior(.basedOnSize)
                }
                .padding(.top, SwiftlyPartSpacing.WhoWatches.coverGap)
                .modifier(Enters(entered: entered, reduce: reduce, delay: LaunchTiming.enterPeopleDelay, scales: true))
                Spacer(minLength: SwiftlyTokens.Spacing.xl)
                SwiftlyGlassTextButton(Text("Nicht mehr fragen")) {
                    guard !out else { return }
                    UserDefaults.standard.set(false, forKey: AskWhoListens.key)
                    close()
                }
                .padding(.bottom, SwiftlyTokens.Spacing.valueGap)
                .modifier(Leaves(out: out, reduce: reduce))
                .modifier(Enters(entered: entered, reduce: reduce, delay: LaunchTiming.enterButtonDelay))
            }
            .frame(maxWidth: .infinity, maxHeight: .infinity)
            .background { LaunchGround(out: out, reduce: reduce, entered: entered) }
            if let flying { circle(flying).ignoresSafeArea().allowsHitTesting(false) }
        }
        .accessibilityElement(children: .contain)
        .accessibilityAddTraits(.isModal)
        .accessibilityAction(.escape, close)
        .accessibilityIdentifier("who-listens")
        .onAppear {
            entered = true
            stage.apply(.entered)
        }
        .onDisappear { flow?.cancel() }
    }

    // MARK: Parts

    @ViewBuilder private func people(_ servers: [Server]) -> some View {
        if servers.count > 1 {
            TabView(selection: $page) {
                ForEach(servers) { server in
                    VStack(spacing: 0) {
                        switcher(server.people)
                        Spacer(minLength: 0)
                    }
                    .tag(server.id)
                }
            }
            .tabViewStyle(.page(indexDisplayMode: .never))
            .frame(height: Self.height(people: servers.map(\.people.count).max() ?? 1, big: wide) + SwiftlyPartSpacing.WhoWatches.coverGap * 2)
            .overlay(alignment: .bottom) { dots(servers.map(\.id)).modifier(Leaves(out: out, reduce: reduce)) }
        } else {
            switcher(servers.first?.people ?? [])
        }
    }

    private func switcher(_ accounts: [AccountRow]) -> some View {
        SwiftlySwitcher(.stage,
                        people: accounts.map { account in
                            SwiftlySwitcherPerson(id: account.key, name: account.userName, image: account.picture,
                                                  picture: account.picture.flatMap { ImageCache.shared.image($0) }, active: account.active)
                        },
                        accent: Theme.accent, line: Theme.line, chosen: picked, flies: flying != nil, big: wide,
                        avatarFrame: { faces[$0] = $1 }, pick: choose)
            .appParts()
    }

    /// One dot per server, as the Player's.
    private func dots(_ ids: [String]) -> some View {
        HStack(spacing: SwiftlyTokens.Spacing.sm) {
            ForEach(ids, id: \.self) { id in
                Button { withAnimation(SwiftlyMotion.resolve(SwiftlyMotion.quick, reduceMotion: reduce)) { page = id } } label: {
                    Circle()
                        .fill(Theme.font.opacity(id == page ? 0.9 : 0.3))
                        .frame(width: 7, height: 7)   // token-lint: allow the Player's pager dots
                        .padding(SwiftlyTokens.Spacing.sm - 1)
                        .contentShape(Rectangle())
                }
                .buttonStyle(.plain)
            }
        }
        .animation(SwiftlyMotion.resolve(SwiftlyMotion.quick, reduceMotion: reduce), value: page)
        .pagerDotsAccessibility(ids: ids, page: $page)
    }

    /// The tallest server's grid, so the dots do not jump between pages.
    private static func height(people count: Int, big: Bool) -> CGFloat {
        let columns = SwiftlySwitcher.stageColumns(people: count, big: big)
        let lines = CGFloat((max(count, 1) + columns - 1) / columns)
        let tile = SwiftlySwitcher.stageAvatar(big: big) + SwiftlyTokens.State.focusRing * 4 + SwiftlyTokens.Spacing.sm
            + SwiftlyTokens.TypeScale.labelFieldMedium.lineHeight
        return lines * tile + (lines - 1) * SwiftlyTokens.Spacing.xl
    }

    /// The picked picture on its way: place, size and ring follow one value, so at 1 it stands exactly on the header's circle.
    private func circle(_ flight: Flight) -> some View {
        let k = flight.to.width / flight.from.width
        return ZStack(alignment: .topLeading) {
            Color.clear
            SwiftlyAvatar(name: flight.name, picture: flight.picture, size: flight.from.width)
                .overlay { Circle().strokeBorder(Theme.margin, lineWidth: 1 / k).opacity(min(max(progress, 0), 1)) }
                .modifier(Travels(from: flight.from, to: flight.to, progress: progress))
        }
    }

    // MARK: The choice

    private func choose(_ key: String) {
        guard picked == nil, let account = accounts.first(where: { $0.key == key }) else { return }
        SwiftlyHaptics.tap(.medium)
        stage.apply(.chose)
        let entrance = LaunchEntrance.shared
        let from = faces[key] ?? .zero, to = entrance.headerProfile
        if !reduce, !wide, from.width > 0, to.width > 0 {
            flying = Flight(name: account.userName, picture: account.picture.flatMap { ImageCache.shared.image($0) }, from: from, to: to)
            withAnimation(SwiftlyMotion.sheetExit.delay(LaunchTiming.leave)) { picked = key }
            withAnimation(LaunchTiming.flight.delay(LaunchTiming.flightStart)) { progress = 1 }
            entrance.playStart()
            flow = Task {
                try? await Task.sleep(for: .seconds(LaunchTiming.flightStart + LaunchTiming.flightRest))
                guard !Task.isCancelled else { return }
                var plain = Transaction()
                plain.disablesAnimations = true
                withTransaction(plain) {
                    entrance.handOver()
                    flying = nil
                }
                finish()
            }
        } else {
            withAnimation(SwiftlyMotion.reducedFade) { picked = key }
            entrance.release(after: 0.05)
            flow = Task {
                try? await Task.sleep(for: .seconds(LaunchTiming.reducedLeave))
                guard !Task.isCancelled else { return }
                finish()
            }
        }
        // The switch does not wait for the motion.
        if !account.active { session.switchTo(account: key) }
    }
}

/// Moves and shrinks the flying picture by one value.
private struct Travels: ViewModifier, Animatable {
    let from: CGRect
    let to: CGRect
    var progress: CGFloat
    nonisolated var animatableData: CGFloat {
        get { progress }
        set { progress = newValue }
    }

    func body(content: Content) -> some View {
        content
            .scaleEffect(1 + (to.width / from.width - 1) * progress)
            .position(x: from.midX + (to.midX - from.midX) * progress, y: from.midY + (to.midY - from.midY) * progress)
    }
}

/// The question, the button and the dots leave on the sheet's exit spring, opacity only.
private struct Leaves: ViewModifier {
    let out: Bool
    let reduce: Bool
    func body(content: Content) -> some View {
        content
            .swiftlyFollowsFade()
            .swiftlyFade(!out)
            .animation(reduce ? SwiftlyMotion.reducedFade : SwiftlyMotion.sheetExit.delay(LaunchTiming.leave), value: out)
    }
}

/// One part of the question coming in after its own delay.
private struct Enters: ViewModifier {
    let entered: Bool
    let reduce: Bool
    let delay: Double
    var scales = false
    func body(content: Content) -> some View {
        content
            .scaleEffect(scales && !entered && !reduce ? LaunchTiming.enterScale : 1)
            .animation(reduce ? nil : SwiftlyMotion.sheet.delay(delay), value: entered)
            .swiftlyFollowsFade()
            .swiftlyFade(entered)
            .animation(reduce ? nil : SwiftlyMotion.standard.delay(delay), value: entered)
    }
}
