import JellyfinKit
import SwiftUI
import SwiftlyDesign
import enum SwiftlyMusicCore.MusicService

/// **The frame of every sign-in page**, built like the Player's form page (`Subpage(form:)`): the look's glow, one block in the
/// reading width that starts at the same height on every page, the way back in its own row, and the buttons in a dock at
/// the bottom edge. The dock is a safe-area inset, so it stands above the keyboard and never behind it. When the keyboard or an
/// error line takes the room, the page moves up by what is missing, as the Player's form page does (`FormEnd`): the fields and
/// the line under them never stand behind the buttons.
///
/// In the wide window (iPad and Mac, `SignInWide`) the buttons follow the block, and the title stands at one height of the window.
struct SignInForm<Content: View, Dock: View>: View {
    /// A title in the pinned row (Quick Connect); every other page says its title in the block.
    var title: String?
    var glow: LookGlow = .soft
    /// `nil`: the first page of a fresh install has no way back.
    let back: (() -> Void)?
    /// The block stands in the middle of the screen (the code; in the wide window also the choice of the server).
    var centred = false
    @ViewBuilder let content: () -> Content
    @ViewBuilder let dock: () -> Dock
    @Environment(\.horizontalSizeClass) private var sizeClass
    @Environment(\.placeClose) private var placeClose
    @Environment(\.signInColumn) private var column
    /// The Mac's settings window keeps its own ground.
    @Environment(\.swiftlyRowSize) private var place
    private var margin: CGFloat { Theme.margin(wide: Theme.isWide(sizeClass)) }
    /// The height of the block on its own, and where its first field starts in it (`nil`: a page without fields stays).
    @State private var blockHeight: CGFloat = 0
    @State private var firstField: CGFloat?
    private var wide: Bool { SignInWide.on(sizeClass) }
    /// The wide window: the block stands in its middle, not in the settings' column.
    private var middle: Bool { centred && wide && column == nil }
    @Environment(\.signInService) private var service

    var body: some View {
        ZStack(alignment: .top) {
            if place == .window {
                SwiftlyWindowMetric.ground.color.ignoresSafeArea()
            } else {
                Theme.reason.ignoresSafeArea()
                LookGlowLayer(glow: glow).ignoresSafeArea().allowsHitTesting(false)
            }
            GeometryReader { geo in
                ScrollViewReader { reader in
                    ScrollView {
                        VStack(spacing: 0) {
                            if wide {
                                // The code's page says its title in the pinned row on the phone; here its place under the mark stays.
                                // In the middle an empty slot would push the block down: only the mark itself stands there.
                                if title != nil {
                                    if !middle { SignInSlot { SignInServiceMark() } } else { SignInServiceMark() }
                                    if !middle || service != nil { Color.clear.frame(height: SwiftlyTokens.Spacing.blockGap) }
                                }
                                content()
                                VStack(spacing: SwiftlyTokens.Spacing.md) { dock() }.padding(.top, SwiftlyTokens.Spacing.xl)
                            } else {
                                content()
                            }
                        }
                            .frame(maxWidth: Theme.formWidth)
                            .padding(.horizontal, margin)
                            .padding(.top, middle ? SwiftlyTokens.Spacing.xl : wide ? max((column?.top ?? SignInWide.top) - geo.safeAreaInsets.top, SwiftlyTokens.Spacing.sm) : SwiftlyTokens.Spacing.sm)
                            .padding(.bottom, SwiftlyTokens.Spacing.xl)
                            // The title bar's room is given back below: the block's middle is the window's middle (the Player's `centredBlock`).
                            .padding(.bottom, middle ? max(geo.safeAreaInsets.top - geo.safeAreaInsets.bottom, 0) : 0)
                            .onGeometryChange(for: CGFloat.self) { $0.size.height } action: { blockHeight = $0 }
                            .coordinateSpace(.named(SignInFormEnd.space))
                            .onPreferenceChange(SignInFirstFieldKey.self) { firstField = $0 }
                            .frame(maxWidth: .infinity, minHeight: geo.size.height, alignment: centred && !wide || middle ? .center : .top)
                            .environment(\.signInRoom, geo.size.width)
                            .id(SignInFormEnd.end)
                    }
                    .scrollBounceBehavior(.basedOnSize)
                    .scrollDismissesKeyboard(.interactively)
                    // One turn later, once the scroll view has its new insets.
                    .onChange(of: SignInFormEnd.travel(block: blockHeight, room: geo.size.height, firstField: firstField)) { _, travel in
                        guard travel != .rest else { return }
                        Task { @MainActor in
                            withAnimation(Theme.motionReduced ? nil : SwiftlyMotion.standard) {
                                if travel == .firstField { reader.scrollTo(SignInFormEnd.first, anchor: .top) }
                                else { reader.scrollTo(SignInFormEnd.end, anchor: .bottom) }
                            }
                        }
                    }
                }
            }
        }
        .overlay(alignment: .topLeading) {
            if wide, column == nil, let back {
                SwiftlyBackButton(perform: back)
                    .padding(.leading, Theme.backInset)
                    .padding(.top, SwiftlyTokens.Spacing.sm)
                    .swiftlyEscapeLayer(back)
            }
        }
        .safeAreaInset(edge: .top, spacing: 0) {
            if wide {
                if let column, let back { SubpageHeader(title: column.title, back: back) }
            } else if let title {
                SubpageHeader(title: title, back: back, bottom: 0) { EmptyView() }
            } else {
                HStack {
                    if let back { SwiftlyBackButton(perform: back) } else { Color.clear.frame(width: SwiftlyTokens.Size.controlHeight, height: SwiftlyTokens.Size.controlHeight) }
                    Spacer()
                    if let placeClose { placeClose.button }
                }
                .padding(.horizontal, Theme.backInset)
                // In a place (Konto's "hinzufügen") arrow and X stand where the page before has them.
                .padding(.top, placeClose == nil ? 0 : Theme.placeSheetTop)
            }
        }
        .safeAreaInset(edge: .bottom, spacing: 0) {
            if !wide {
            VStack(spacing: SwiftlyTokens.Spacing.xs) { dock() }
                .frame(maxWidth: Theme.formWidth)
                .padding(.horizontal, margin)
                .padding(.bottom, SwiftlyTokens.Spacing.md)
                .frame(maxWidth: .infinity)
                // The buttons stand on the page's own ground: a line scrolled this far fades out above them.
                .background {
                    Theme.reason.ignoresSafeArea(edges: .bottom)
                        .overlay(alignment: .top) {
                            LinearGradient(colors: [Theme.reason.opacity(0), Theme.reason], startPoint: .top, endPoint: .bottom)
                                .frame(height: SwiftlyTokens.Spacing.md)
                                .offset(y: -SwiftlyTokens.Spacing.md)
                                .allowsHitTesting(false)
                        }
                }
            }
        }
    }
}

/// **The sign-in in the wide window** (template „Music-Gross-2026-12", `einst.py`): the phone's pages, laid out from the top.
@MainActor
enum SignInWide {
    /// Where the slot above the title begins, from the window's top edge: the title stands at 304.
    static let top: CGFloat = 172             // token-lint: allow template: title at 304 under the slot and its gap
    /// The same in the right column of the settings, whose own title stands over the block: 339.
    static let columnTop: CGFloat = 207       // token-lint: allow template: title at 339 in the settings' column
    /// Three service tiles side by side reach this far over the form on both sides.
    static let tilesOver: CGFloat = 66        // token-lint: allow template: 3 x 176 and two gaps around the 420 form

    /// How far the tiles may reach over a form in this much room.
    static func tilesOver(room: CGFloat) -> CGFloat {
        let free = room - 2 * Theme.margin(wide: true)
        return min(tilesOver, max((free - min(free, Theme.formWidth)) / 2, 0))
    }

    static func on(_ sizeClass: UserInterfaceSizeClass?) -> Bool {
        #if SWIFTLY_MUSIC_WIDE
        Theme.isWide(sizeClass)
        #else
        false
        #endif
    }
}

/// The buttons of a sign-in page: on the phone the quiet links stand over the white button at the bottom edge, in the wide
/// window under it.
struct SignInButtons<Primary: View, Links: View>: View {
    @ViewBuilder let primary: Primary
    @ViewBuilder let links: Links
    @Environment(\.horizontalSizeClass) private var sizeClass

    var body: some View {
        if SignInWide.on(sizeClass) { primary; links } else { links; primary }
    }
}

/// A sign-in that stands in the right column of the settings instead of over the whole window.
struct SignInColumn: Equatable {
    /// The page's title over the block ("Konto hinzufügen").
    let title: String
    /// Another person for a server that is known: the way back leaves the page instead of asking for an address.
    var knownServer = false
    /// Where the title begins, from the page's top; the Mac's window is lower than the iPad's column.
    let top: CGFloat
}

extension EnvironmentValues {
    /// The service of the server a sign-in page asks.
    @Entry var signInService: MusicService?
    /// iPad and Mac: the sign-in stands in the settings.
    @Entry var signInColumn: SignInColumn?
    /// The width a sign-in page has.
    @Entry var signInRoom: CGFloat = 0
}

/// The mark of the server's service, once it is known.
struct SignInServiceMark: View {
    @Environment(\.signInService) private var service
    var body: some View { if let service { ServiceMark(service: service) } }
}

/// How far a sign-in page has to move so that its end stays above the buttons (the Player's `FormEnd.travel`).
enum SignInFormEnd {
    static let space = "sign-in-form", end = "sign-in-form-end", first = "sign-in-form-first-field"

    enum Travel: Equatable {
        /// Everything fits, or the page has no field.
        case rest
        /// The end is this far out of sight and may come up.
        case end(CGFloat)
        /// More is missing than stands above the first field: the field stays in sight, no further.
        case firstField
    }

    static func travel(block: CGFloat, room: CGFloat, firstField: CGFloat?) -> Travel {
        guard let firstField, room > 0 else { return .rest }
        let missing = (block - room).rounded(.up)
        return missing <= 0 ? .rest : missing <= firstField ? .end(missing) : .firstField
    }
}

private struct SignInFirstFieldKey: PreferenceKey {
    static let defaultValue: CGFloat? = nil
    static func reduce(value: inout CGFloat?, nextValue: () -> CGFloat?) { value = value ?? nextValue() }
}

extension View {
    /// Marks the first field of a sign-in page: it stays in sight when the page moves up for the keyboard.
    func signInFirstField() -> some View {
        id(SignInFormEnd.first)
            .background {
                GeometryReader { box in
                    Color.clear.preference(key: SignInFirstFieldKey.self, value: box.frame(in: .named(SignInFormEnd.space)).minY)
                }
            }
    }
}

/// The picture above a page's title (app icon, service mark, a person): one fixed slot, so the title stands at the same
/// height on every page, with or without a picture.
struct SignInSlot<Content: View>: View {
    @ViewBuilder let content: Content

    var body: some View {
        Color.clear.frame(maxWidth: .infinity).frame(height: 112).overlay { content }   // token-lint: allow the Player's `LoginSlot`
    }
}

/// A text link of a sign-in page; `accent` for the other way in (Quick Connect).
struct SignInLink: View {
    let title: Text
    var accent = false
    let action: () -> Void

    var body: some View {
        Button(action: action) { title }
            .buttonStyle(.quietLink(accent: accent))
            .frame(maxWidth: .infinity)
    }
}
