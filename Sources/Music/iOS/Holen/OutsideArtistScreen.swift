import SwiftUI
import SwiftlyDesign
import SwiftlyMusicCore

/// **The page of an artist the library lacks**: photo, name, "Alle holen", and the releases in the core's sections, each
/// tile with where it stands.
struct HolenArtistScreen: View {
    let key: String
    let bottomClearance: CGFloat
    let back: () -> Void

    @Environment(\.musicPush) private var push
    @Environment(\.sectionActive) private var sectionActive
    @Environment(\.horizontalSizeClass) private var sizeClass
    private let requests = AppCore.shared.session.requests

    private var screen: OutsideArtistScreen { requests.part.artists.first { $0.key == key }?.screen ?? .loading }

    var body: some View {
        page
            .requestNotice()
            .followsRequests(sectionActive)
            .onAppear { requests.openArtist(key) }
            .onDisappear { requests.closeArtist(key) }
    }

    @ViewBuilder
    private var page: some View {
        switch screen {
        case .error(let message, let retry):
            PageFailed(title: String(localized: "Künstler nicht geladen"), message: message, retry: retry,
                       action: { requests.retryPage(key) }, back: back)
        // One branch, so the rails fade in on the page that stands.
        case .loading, .loaded: content(loaded)
        }
    }

    private var loaded: OutsideArtist? {
        if case .loaded(let artist) = screen { return artist }
        return nil
    }

    private func content(_ artist: OutsideArtist?) -> some View {
        MusicContentPage(title: artist?.name ?? "", hero: OutsideHero.hero(url: artist?.imageUrl, key: key, loading: artist == nil, person: true),
                         bottomClearance: bottomClearance, sleeve: sleeve(artist), round: true, back: back) {
            if let artist {
                RequestBlock(key: artist.key, ask: String(localized: "Alle holen"), open: String(localized: "Zum Künstler"),
                             openLibrary: artist.libraryId.map { id in { push(.artist(id: id)) } }, centred: true)
            } else {
                PageActionsPlaceholder(fields: 0)
            }
        } content: {
            ZStack(alignment: .top) {
                if let artist { releases(artist).transition(.opacity) }
            }
            .animation(Theme.reveal, value: artist == nil)
        }
    }

    private func sleeve(_ artist: OutsideArtist?) -> SleeveText {
        guard let artist else { return SleeveText(bars: .plain) }
        return SleeveText(title: artist.name, facts: artist.libraryId == nil ? String(localized: "Noch nicht in deiner Bibliothek") : artist.line ?? "")
    }

    private func releases(_ artist: OutsideArtist) -> some View {
        VStack(alignment: .leading, spacing: SwiftlyTokens.Spacing.railGap) {
            ForEach(artist.sections, id: \.title) { section in
                OutsideRail(title: section.title) {
                    ForEach(section.items, id: \.key) { item in
                        OutsideTile(key: item.key, kind: item.kind, title: item.title, line: item.line, imageUrl: item.imageUrl,
                                    side: StartMetric.tileSide(wide: Theme.isWide(sizeClass)), zoomRow: "artist-" + section.title) {
                            if let route = HolenRoute.route(for: item.key) { push(route) }
                        }
                    }
                }
            }
        }
        .padding(.top, 20)   // token-lint: allow template Fehlender Künstler: 32 from the button to the heading
    }
}
