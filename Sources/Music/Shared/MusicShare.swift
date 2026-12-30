// Compiled only with the switch (project-music.yml, `SWIFTLY_SHARE_FLAG`): a store build does not contain it.
#if SWIFTLY_SHARE
import SwiftUI
import SwiftlyDesign

// **What the shared pages for connecting devices (`ShareRun`, `ShareViews`, `TVShare`) need of the app, in Music's words.**
// The Player has these names in files Music does not take along; the pages themselves are the same files in both apps.
//
// iPhone, iPad and Mac: `MusicConnectedDevicesRow` in the settings, `musicScannedCodes()` on the root. Apple TV:
// `TVConnectedDevicesView(close:)` as a full page, its row while `SupportModel.shared.connectsDevices`.

#if !os(tvOS)   // Apple TV has it beside its search (`MusicTVSearch`)
extension AppCore {
    nonisolated static var language: String {
        Bundle.main.preferredLocalizations.first.map { String($0.prefix(2)) } ?? "en"
    }
}
#endif

extension SwiftlyStatusPage {
    /// A status whose words come from the core at run time, in Music's look.
    init(_ mode: SwiftlyStatusMode, placement: SwiftlyStatusPlacement = .page, symbol: String,
         verbatimTitle: String, verbatimText: String?, primary: (title: LocalizedStringKey, perform: () -> Void)? = nil) {
        self.init(mode, placement: placement, symbol: Image(icon: symbol, size: nil), title: Text(verbatim: verbatimTitle),
                  text: verbatimText.map { Text(verbatim: $0) },
                  primary: primary.map { SwiftlyStatusAction(Text($0.title), perform: $0.perform) }, look: MusicPartsA.statusLook)
    }
}

#if os(iOS)
/// The ground of a page: the app's, in the Mac's settings window that window's.
struct PageGround: View {
    @Environment(\.swiftlyRowSize) private var rowSize
    var body: some View { (rowSize == .window ? SwiftlyWindowMetric.ground.color : Theme.reason).ignoresSafeArea() }
}

/// The top of these pages in the Mac's settings window: the way back and the title on the window's own line, beside its X.
private struct ShareWindowHeader: View {
    let title: String
    let back: () -> Void
    private typealias Window = SwiftlyWindowMetric

    var body: some View {
        HStack(spacing: SwiftlyTokens.Spacing.md) {
            Button(action: back) {
                Image(icon: "chevron.left", size: Window.roundGlyph).font(.app(size: Window.roundGlyph)).foregroundStyle(Theme.fontQuiet)
            }
            .buttonStyle(SwiftlyWindowButtonStyle(round: true))
            .accessibilityLabel(Text("Zurück"))
            Text(verbatim: title).windowText(Window.title).foregroundStyle(Theme.font).lineLimit(1)
                .accessibilityAddTraits(.isHeader)
            Spacer(minLength: 0)
        }
        .padding(.leading, Window.headerTrail)
        .padding(.trailing, Window.headerTrail + Window.round + SwiftlyTokens.Spacing.sm)
        .frame(height: Window.header)
        .background { Window.ground.color }
    }
}

/// The Player's page frame over Music's own header: a list page, or a form with its buttons under the content.
struct Subpage<Content: View, Dock: View>: View {
    private let title: String
    private let back: () -> Void
    private let content: Content
    private let dock: Dock?
    @Environment(\.wide) private var wide

    init(title: String, back: @escaping () -> Void, @ViewBuilder content: () -> Content) where Dock == EmptyView {
        self.title = title
        self.back = back
        self.content = content()
        dock = nil
    }

    init(form title: String, back: @escaping () -> Void, @ViewBuilder content: () -> Content, @ViewBuilder dock: () -> Dock) {
        self.title = title
        self.back = back
        self.content = content()
        self.dock = dock()
    }

    @Environment(\.swiftlyRowSize) private var rowSize
    private var inWindow: Bool { rowSize == .window }
    private var margin: CGFloat { inWindow ? SwiftlyWindowMetric.page : Theme.margin(wide: wide) }

    var body: some View {
        if inWindow {
            VStack(spacing: 0) {
                ShareWindowHeader(title: title, back: back)
                page.musicParts()
            }
            .background { PageGround() }
            .musicOwnHeader()
        } else {
            page
                .musicParts()
                .fadingUnderSubpageHeader(title: title, back: back)
                .musicOwnHeader()
        }
    }

    @ViewBuilder private var page: some View {
        if let dock {
            ZStack(alignment: .top) {
                PageGround()
                ScrollView {
                    VStack(spacing: 0) {
                        content
                        // Wide, the buttons belong to the group; the phone keeps them at the bottom edge, above the keyboard.
                        if wide { VStack(spacing: SwiftlyTokens.Spacing.xs) { dock }.padding(.top, SwiftlyTokens.Spacing.blockGap) }
                    }
                    .padding(.horizontal, margin)
                    .padding(.bottom, SwiftlyTokens.Spacing.xl)
                    .musicReadColumn(wide: wide)
                }
                .scrollIndicators(.hidden)
                .scrollBounceBehavior(.basedOnSize)
                .safeAreaInset(edge: .bottom, spacing: 0) {
                    if !wide {
                        VStack(spacing: SwiftlyTokens.Spacing.xs) { dock }
                            .padding(.horizontal, Theme.margin(wide: false))
                            .padding(.bottom, SwiftlyTokens.Spacing.md)
                            .background { Theme.reason.ignoresSafeArea(edges: .bottom) }
                    }
                }
            }
        } else {
            content
        }
    }
}

/// The row "Verbundene Geräte" under the support; nothing while this device has nothing to share.
struct MusicConnectedDevicesRow: View {
    @State private var opened = false

    var body: some View {
        if SupportModel.shared.connectsDevices {
            SettingGroup {
                SwiftlyRow(.navigation, symbol: "laptopcomputer", title: Text(verbatim: ShareWords.devices), action: { opened = true })
            }
            .navigationDestination(isPresented: $opened) { ConnectedDevicesView() }
        }
    }
}

extension ConnectDeviceRoute: Identifiable {
    var id: Self { self }
}

extension View {
    /// A code scanned with the camera opens "Gerät verbinden" over the app, filled in; whoever has no support yet buys first.
    func musicScannedCodes() -> some View { modifier(MusicScannedCodes()) }
}

private struct MusicScannedCodes: ViewModifier {
    @State private var shown: ConnectDeviceRoute?

    func body(content: Content) -> some View {
        content
            .onOpenURL { ScannedCode.shared.came($0) }
            // It waits while the support page stands: two presentations at once would collide.
            .onChange(of: ready, initial: true) { _, now in if now { Task { await show() } } }
            .sheet(item: $shown) { route in
                NavigationStack { ConnectDeviceView(scanned: route.code) }
                    .environment(\.placeClose, PlaceClose { shown = nil })   // the same one-row header as in the settings
                    .preferredColorScheme(.dark)
            }
    }

    private func show() async {
        try? await Task.sleep(for: .milliseconds(600))
        // The support page came up meanwhile: the code waits on.
        guard ready, let route = ScannedCode.shared.take() else { return }
        if await ScannedCode.shared.handOver(route) { return }
        if await ScannedCode.shared.buyFirst(route) { MusicSupport.shared.open() } else { shown = route }
    }

    private var ready: Bool { ScannedCode.shared.waiting != nil && !SupportModel.shared.presented }
}
#endif
#endif
