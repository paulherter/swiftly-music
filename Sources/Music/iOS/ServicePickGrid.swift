import SwiftUI
import SwiftlyDesign
import SwiftlyMusicCore

/// **"Welchen Server hast du?"**: the first page of a fresh install. The choice only decides which mark the next page shows;
/// the core finds out by itself what answers at the address.
struct ServicePickPage: View {
    let services: [ServiceRow]
    /// `nil` on the first start.
    let leave: (() -> Void)?
    /// `nil`: straight to the address.
    let pick: (MusicService?) -> Void
    @Environment(\.horizontalSizeClass) private var sizeClass
    @Environment(\.signInColumn) private var column

    var body: some View {
        SignInForm(glow: .bright, back: leave, centred: SignInWide.on(sizeClass)) {
            SignInSlot { if column == nil { AppIconMark(height: 72) } }   // token-lint: allow the Player's first page
            SwiftlyLoginTitle(title: String(localized: "Welchen Server hast du?"), look: .app)
                .padding(.top, SwiftlyTokens.Spacing.blockGap)
            if SignInWide.on(sizeClass) {
                ServiceTilesWide(choices: services.map { choice($0.service) })
            } else {
                SwiftlyKindGrid(services.map { choice($0.service) }, margin: SwiftlyTokens.Spacing.page, centersLast: true, look: .app)
            }
        } dock: {
            SignInLink(title: Text("Adresse eingeben")) { pick(nil) }
        }
    }

    private func choice(_ service: MusicService) -> SwiftlyKindChoice {
        SwiftlyKindChoice(id: service.identifier, mark: AnyView(ServiceMark(service: service, showsName: false).accessibilityHidden(true)),
                          name: service.isWordmark ? nil : Text(verbatim: service.brandName),
                          label: Text(verbatim: service.brandName), identifier: service.identifier) { pick(service) }
    }
}

/// The three services side by side, reaching over the form as far as the window or the column has room.
private struct ServiceTilesWide: View {
    let choices: [SwiftlyKindChoice]
    @Environment(\.signInRoom) private var room

    var body: some View {
        SwiftlyKindGrid(choices, margin: -SignInWide.tilesOver(room: room), columns: 3, look: .app)
    }
}
