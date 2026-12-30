import SwiftlyDesign
import SwiftUI

/// **The row at the top of every wide page**: the sidebar's button while it is folded, the way back, the search field and the
/// profile picture. The field is Suche's own (`MusicSearchInput`): the page shows the results, whoever types.
struct WideTopRow: View {
    @Bindable var input: MusicSearchInput
    /// Opens the folded sidebar over the page; `nil` while it stands beside it.
    let sidebar: (() -> Void)?
    /// `nil` at a place's root.
    let back: (() -> Void)?
    /// The field has the cursor: Suche comes to the front.
    let search: () -> Void
    let submit: () -> Void
    @FocusState private var focused: Bool

    var body: some View {
        row
            .frame(height: WideMetric.rowHeight)
            .padding(.leading, WideMetric.pageMargin)   // the way back over the page's title
            .padding(.trailing, WideMetric.margin)
            .padding(.leading, WideMetric.desktop && sidebar != nil ? WideMetric.lights : 0)
            .onChange(of: focused) { _, now in
                if input.focused != now { input.focused = now }
                if now { search() }
            }
            .onChange(of: input.focused, initial: true) { _, wanted in if focused != wanted { focused = wanted } }
    }

    /// The way back always stands, dim where there is none; field and picture are as tall as it is.
    private var row: some View {
        HStack(spacing: SwiftlyTokens.Spacing.sm) {
            if let sidebar {
                WideGlassButton(symbol: "line.3.horizontal", label: Text("Seitenleiste einblenden"), glyph: SwiftlyTopRow.glyph(20), action: sidebar)   // token-lint: allow template: glyph of the row
                    .swiftlyTopDisc()
                    .accessibilityIdentifier("top-sidebar")
            }
            SwiftlyTopSearch(WideMetric.desktop ? .mac : .search) { field } picture: { WideProfile() } lead: {
                WideGlassButton(symbol: "chevron.left", label: Text("Zurück"), glyph: SwiftlyTopRow.glyph(20)) { back?() }   // token-lint: allow template: glyph of the row
                    .disabled(back == nil)
                    .opacity(back == nil ? SwiftlyTokens.State.disabledOpacity : 1)
                    .accessibilityIdentifier("top-back")
            }
        }
    }

    private var field: some View {
        SwiftlySearchField(.floating, text: $input.text, placeholder: Text("Songs, Alben und Künstler"),
                           clearLabel: Text("Eingabe löschen"),
                           icon: Image(icon: "magnifyingglass", size: SwiftlyTokens.TypeScale.labelField.size),
                           clearIcon: Image(icon: "xmark.circle.fill", size: SwiftlyTokens.TypeScale.labelField.size),
                           focused: $focused, onSubmit: submit)
            .environment(\.swiftlyTypeface, .app)
    }
}

/// The profile picture as tall as the search field (`avatarTopBar`); it opens Einstellungen.
struct WideProfile: View {
    private let session = AppCore.shared.session
    @Environment(\.musicPush) private var push
    @State private var place = WideMenuPlace()
    private static let side = SwiftlyTopRow.height
    private static let edge = 480   // token-lint: allow pixels of the stored picture, as `AccountCircle`

    var body: some View {
        if let account = session.accounts.rows.first(where: \.active) {
            let address = account.imageUrl.flatMap(URL.init(string:))
            Button { if WideMetric.desktop { WideMenus.profile(at: place.frame) { push(.settings) } } else { push(.settings) } } label: {
                WideProfilePicture(name: account.userName, address: address, stored: address.flatMap { ImageCache.shared.imageOrStored($0, edge: Self.edge) })
                    .id(account.key)
                    // "Wer hört?": the picked picture flies to this place and hands over to it.
                    .opacity(LaunchEntrance.shared.profileHeld ? 0 : 1)
                    .transaction(value: LaunchEntrance.shared.profileHeld) { $0.animation = nil }
                    .onGeometryChange(for: CGRect.self) { $0.frame(in: .global) } action: { LaunchEntrance.shared.headerProfile = $0 }
                    .frame(width: Self.side, height: Self.side)
                    .wideMenuPlace(place)
                    .contentShape(Circle())
            }
            .buttonStyle(Theme.PressButton())
            .accessibilityLabel(Text("Profil"))
        }
    }
}

struct WideProfilePicture: View {
    let name: String
    let address: URL?
    var side = WideMetric.profile
    @State private var picture: Image?
    @State private var missing = false

    init(name: String, address: URL?, stored: Image?, side: CGFloat? = nil) {
        self.name = name
        self.address = address
        if let side { self.side = side }
        _picture = State(initialValue: stored)
    }

    var body: some View {
        SwiftlyAvatar(name: name, picture: picture, size: side, ring: Theme.margin,
                      awaiting: address != nil && picture == nil && !missing)
            .animation(Theme.reveal, value: picture == nil)
            .pictureTask(address) {
                guard let address else { picture = nil; return }
                if let present = ImageCache.shared.image(address) { picture = present; return }
                picture = await ImageCache.shared.load(address, onDevice: true)
                missing = picture == nil
            }
            .accessibilityHidden(true)
    }
}
