import SwiftlyDesign
import SwiftlyMusicCore
import SwiftUI

private typealias Window = SwiftlyWindowMetric

/// **"Einstellungen" on the Mac**: a window over the app, on the left the areas, on the right the page. The app stands still
/// behind it. The X, Escape and a click beside it close it; from a page behind the first one Escape leads back.
struct WideSettingsWindow: View {
    let close: () -> Void
    @State private var shown: WideSettingsPage
    @State private var path: NavigationPath
    /// The page behind the area's own.
    @State private var deeper: WideSettingsDeeper?
    @Environment(\.windowRisen) private var risen
    @Environment(\.accessibilityReduceMotion) private var reduceMotion

    init(close: @escaping () -> Void) {
        self.close = close
        let (page, deeper) = WideSettingsDoor.shared.take()
        _shown = State(initialValue: page ?? WideSettings.firstShown)
        _path = State(initialValue: deeper.map { NavigationPath([$0]) } ?? WideSettings.firstStart)
        _deeper = State(initialValue: deeper ?? WideSettings.firstDeeper)
    }

    private struct Area { let page: WideSettingsPage; let symbol: String; let title: LocalizedStringKey }
    private static let areas = [
        Area(page: .konto, symbol: "person", title: "Konto"), Area(page: .wiedergabe, symbol: "play", title: "Wiedergabe"),
        Area(page: .aussehen, symbol: "paintpalette", title: "Aussehen"), Area(page: .downloads, symbol: "arrow.down.circle", title: "Downloads"),
        Area(page: .server, symbol: "server.rack", title: "Server"), Area(page: .hilfe, symbol: "lifepreserver", title: "Hilfe"),
    ]

    var body: some View {
        GeometryReader { box in
            ZStack {
                Window.scrim.color
                    .contentShape(Rectangle())
                    .onTapGesture(perform: close)
                    .accessibilityHidden(true)
                window
                    .frame(width: min(Window.size.width, box.size.width - 2 * Window.margin),
                           height: min(Window.size.height, box.size.height - 2 * Window.margin))
                    .scaleEffect(risen || reduceMotion ? 1 : Window.enterScale)
            }
            .frame(width: box.size.width, height: box.size.height)
        }
        .ignoresSafeArea()
        .environment(\.wide, true)
        .environment(\.swiftlyRowSize, .window)
        .swiftlyRowMenuHost()
        .swiftlyEscapeLayer(back)
        .onDisappear { WideSettingsQuestions.shared.close() }
        .onChange(of: MusicSupport.shared.looksAsked, initial: true) { _, asked in
            guard asked else { return }
            path = NavigationPath()
            deeper = nil
            shown = .aussehen
        }
    }

    private var window: some View {
        let shape = RoundedRectangle(cornerRadius: Window.radius, style: .continuous)
        return HStack(spacing: 0) {
            sidebar
            pane
        }
        .background(Window.ground.color)
        .clipShape(shape)
        .overlay { shape.strokeBorder(PlayerInk.white.opacity(0.12), lineWidth: SwiftlyTokens.Size.edgeHairline).allowsHitTesting(false) }   // token-lint: allow edge of the window
        .contentShape(shape)
        .accessibilityElement(children: .contain)
        .accessibilityAddTraits(.isModal)
        .accessibilityAction(.escape, back)
        .accessibilityIdentifier("settings-window")
    }

    private func back() { if path.isEmpty { close() } else { path.removeLast() } }

    // MARK: Areas

    private var sidebar: some View {
        SwiftlyWindowSidebar(title: Text("Einstellungen"),
                             items: Self.areas.map { .init(id: $0.page, title: Text($0.title), glyph: Image(icon: $0.symbol, size: Window.areaIcon)) },
                             selected: shown, look: AppRow.look) { area in
            path = NavigationPath()
            deeper = nil
            shown = area
        }
    }

    // MARK: Page

    /// The sign-in and a licence bring a header of their own.
    private var ownHeader: Bool {
        switch deeper {
        case .addAccount, .addServer, .quickConnect: !path.isEmpty
        #if SWIFTLY_SHARE
        case .devices: !path.isEmpty
        #endif
        default: path.count > 1
        }
    }

    private var title: LocalizedStringKey {
        if !path.isEmpty {
            if deeper == .licenses { return "Open-Source-Lizenzen" }
            if deeper == .news { return "Was ist neu" }
        }
        return Self.areas.first { $0.page == shown }?.title ?? ""
    }

    private var pane: some View {
        VStack(spacing: 0) {
            if !ownHeader {
                HStack(spacing: SwiftlyTokens.Spacing.md) {
                    if !path.isEmpty {
                        disc("chevron.left", Text("Zurück"), action: back)
                    }
                    Text(title)
                        .windowText(Window.title)
                        .foregroundStyle(Theme.font)
                        .accessibilityAddTraits(.isHeader)
                    Spacer(minLength: 0)
                }
                .padding(.leading, path.isEmpty ? Window.headerLead : Window.headerTrail)
                .frame(height: Window.header)
            }
            NavigationStack(path: $path) {
                page
                    .id(shown)
                    .toolbar(.hidden, for: .navigationBar)
                    .navigationDestination(for: WideSettingsDeeper.self) { WideSettings.deeper($0).musicOwnHeader().environment(\.swiftlyRowSize, .window) }   // a pushed page does not get the window's own
                    .navigationDestination(for: LicenseRoute.self) { route in
                        if let component = LicenseState.shared?.component(id: route.id) {
                            LicenseView(component: component).environment(\.swiftlyRowSize, .window)
                        }
                    }
            }
            .environment(\.windowOpen) { page in
                deeper = page
                path.append(page)
            }
        }
        .overlay(alignment: .topTrailing) {
            disc("xmark", Text("Schließen"), action: close)
                .frame(height: Window.header)
                .padding(.trailing, Window.headerTrail)
                .accessibilityIdentifier("settings-close")
        }
    }

    private func disc(_ symbol: String, _ label: Text, action: @escaping () -> Void) -> some View {
        Button(action: action) {
            Image(icon: symbol, size: Window.roundGlyph).font(.app(size: Window.roundGlyph)).foregroundStyle(Theme.fontQuiet)
        }
        .buttonStyle(SwiftlyWindowButtonStyle(round: true))
        .accessibilityLabel(label)
    }

    @ViewBuilder private var page: some View {
        switch shown {
        case .konto: WindowAccountPage()
        case .wiedergabe: WindowPlaybackPage()
        case .downloads: WindowDownloadPage()
        case .aussehen: WindowLookPage()
        case .server: WindowServerPage()
        case .hilfe: WindowHelpPage()
        #if SWIFTLY_SHARE
        case .devices: ConnectedDevicesView()   // never an area of the window: it stands behind "Konto"
        #endif
        }
    }
}

/// The window comes up a little and goes the same way; the shade behind it only fades.
struct WideWindowRise: Transition {
    func body(content: Content, phase: TransitionPhase) -> some View {
        content.environment(\.windowRisen, phase.isIdentity).opacity(phase.isIdentity ? 1 : 0)
    }
}

extension EnvironmentValues {
    @Entry var windowRisen = true
    /// Opens a page behind the window's page.
    @Entry var windowOpen: @MainActor (WideSettingsDeeper) -> Void = { _ in }
}

extension View {
    /// A type step of the settings window.
    func windowText(_ token: TypeToken) -> some View {
        growing(token.size, token.weight.fontWeight).tracking(AppFont.onest ? token.tracking : 0)
    }
}

/// A page of the window: groups under each other.
struct WindowPage<Content: View>: View {
    @ViewBuilder let content: () -> Content

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 0) { content() }
                .frame(maxWidth: .infinity, alignment: .leading)
                .padding(.top, Window.pageTop - Window.groupTop)   // a group brings its own room above it
                .padding(.bottom, Window.pageBottom)
        }
        .scrollIndicators(.hidden)
        .scrollBounceBehavior(.basedOnSize)
        .background(Window.ground.color.ignoresSafeArea())
    }
}
