import SwiftUI
import SwiftlyDesign
import SwiftlyMusicCore

/// A service's mark as the brand ships it (never redrawn), the same on its tile and above the pages that follow.
/// Engine and Jellyfin are wordmarks; Navidrome's file is a mark alone, so its name stands under it.
struct ServiceMark: View {
    let service: MusicService
    /// The tile sets the name itself.
    var showsName = true
    /// Apple TV draws the marks larger, with Navidrome's name beside its mark.
    var scale: CGFloat = 1

    var body: some View {
        stack {
            Image(service.brand).resizable().scaledToFit().frame(height: service.markHeight * scale)
            if showsName, !service.isWordmark {
                name.foregroundStyle(Theme.font)
            }
        }
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(Text(verbatim: service.brandName))
    }

    private var name: some View {
        #if os(tvOS)
        Text(verbatim: service.brandName).font(.app(size: SwiftlyTokens.TypeScale.headingCategory.size * scale, weight: .semibold))
        #else
        Text(verbatim: service.brandName).growing(SwiftlyTokens.TypeScale.headingCategory.size * scale, .semibold)
        #endif
    }

    private var stack: AnyLayout {
        #if os(tvOS)
        AnyLayout(HStackLayout(spacing: SwiftlyTokens.TV.Spacing.sm))
        #else
        AnyLayout(VStackLayout(spacing: SwiftlyTokens.Spacing.sm))
        #endif
    }
}

extension MusicService {
    var brand: String {
        switch self {
        case .engine: "EngineTileMark"
        case .jellyfin: "BrandJellyfin"
        case .navidrome: "BrandNavidromeIcon"
        }
    }

    /// The heights that give the marks the same weight, as the Player's tiles.
    var markHeight: CGFloat {
        switch self {
        case .engine: 42      // token-lint: allow the Player's Engine tile mark
        case .jellyfin: 36.4  // token-lint: allow the Player's 26 pt pill times 1.4
        case .navidrome: 36   // token-lint: allow the tile's mark box
        }
    }

    var isWordmark: Bool { self != .navidrome }

    /// Brand names are not translated.
    var brandName: String {
        switch self {
        case .engine: "Swiftly Engine"
        case .jellyfin: "Jellyfin"
        case .navidrome: "Navidrome"
        }
    }

    /// Read by the UI proofs.
    var identifier: String {
        switch self {
        case .engine: "service-engine"
        case .jellyfin: "service-jellyfin"
        case .navidrome: "service-navidrome"
        }
    }
}
