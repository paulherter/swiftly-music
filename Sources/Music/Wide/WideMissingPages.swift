import SwiftlyDesign
import SwiftlyMusicCore
import SwiftUI
import UIKit

/// **An album the library lacks, on iPad and Mac**: the album's own page (`WideDetailPage`), only the white button asks for it
/// and says under itself where that stands (`RequestBlock`, the phone's). Its songs can only be read.
struct WideMissingAlbumPage: View {
    let key: String
    let bottomClearance: CGFloat

    @Environment(\.musicPush) private var push
    @Environment(\.sectionActive) private var sectionActive
    private let requests = AppCore.shared.session.requests

    var body: some View {
        let screen = requests.album(key)
        WideHold(waits: screen == .loading) { loads in page(loads ? .loading : screen) }
            .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .top)
            .wideGround(nil)
            .followsRequests(sectionActive)
            .onAppear { requests.openAlbum(key) }
            .onDisappear { requests.closeAlbum(key) }
    }

    @ViewBuilder private func page(_ screen: OutsideAlbumScreen) -> some View {
        switch screen {
        case .error(let message, let retry):
            WideFailed(title: String(localized: "Album nicht geladen"), line: message, retry: retry) { requests.retryPage(key) }
                .musicPushedChrome()
                .transition(.opacity)
        case .loading: content(nil).transition(.opacity)
        case .loaded(let album): content(album).transition(.opacity)
        }
    }

    private func content(_ album: OutsideAlbum?) -> some View {
        WideDetailPage(head: WideDetailHead(text: words(album), hero: OutsideHero.hero(url: album?.imageUrl, key: key, loading: album == nil)),
                       bottomClearance: bottomClearance, rows: album.map { $0.tracks.indices.map(String.init) } ?? []) {
            if let album {
                RequestBlock(key: album.key, ask: String(localized: "Album holen"), open: String(localized: "Zum Album"),
                             openLibrary: album.libraryId.map { id in { push(.album(id: id)) } })
            } else { PageActionsPlaceholder(fields: 0).wideShapes() }
        } content: { _ in
            ZStack(alignment: .top) {
                if let album { songs(album).transition(.opacity) } else { WideTrackShapes().wideShapes().transition(.opacity) }
            }
        }
    }

    private func words(_ album: OutsideAlbum?) -> SleeveText {
        guard let album else { return SleeveText() }
        var facts = [album.kindLabel, album.year.map { String($0) }].compactMap { $0 }
        if !album.tracks.isEmpty { facts.append(String(localized: "\(album.tracks.count) Songs")) }
        return SleeveText(title: album.title, line: album.artist, openLine: album.artistKey.map { artist in { push(.outsideArtist(key: artist)) } },
                          facts: facts.joined(separator: " · "))
    }

    private func songs(_ album: OutsideAlbum) -> some View {
        let discs = Set(album.tracks.map(\.disc)).count > 1
        let rows = album.tracks.enumerated().map { at, track in Self.row(track, at: at, heading: discs && (at == 0 || album.tracks[at - 1].disc != track.disc)) }
        return LazyVStack(alignment: .leading, spacing: 0) {
            ForEach(rows, id: \.place) { row in
                if let disc = row.discTitle { WideDiscHeading(title: disc, first: row.index == 0) }
                WideTrackLine(row: row, hovers: false) { EmptyView() }
                    .accessibilityElement(children: .combine)
            }
        }
        .scrollTargetLayout()
    }

    /// The catalogue's song as a row of the album page. Nothing of it plays or loads.
    private static func row(_ track: OutsideTrack, at place: Int, heading: Bool) -> TrackRow {
        TrackRow(id: track.key ?? "", index: UInt32(place), number: track.index, title: track.title, extraArtists: nil, duration: track.duration,
                 playing: false, favourite: false, artistId: nil, download: .notLoaded, artists: [], disc: track.disc,
                 discTitle: heading ? String(localized: "CD \(String(track.disc))") : nil)
    }
}

/// **An artist the library lacks**: the artist's own page with "Alle holen", and what there is of them in the core's sections.
/// A tile's plus asks at once, the tile opens its page.
struct WideMissingArtistPage: View {
    let key: String
    let bottomClearance: CGFloat

    @Environment(\.musicPush) private var push
    @Environment(\.sectionActive) private var sectionActive
    private let requests = AppCore.shared.session.requests

    private var screen: OutsideArtistScreen { requests.part.artists.first { $0.key == key }?.screen ?? .loading }

    var body: some View {
        let screen = screen
        WideHold(waits: screen == .loading) { loads in page(loads ? .loading : screen) }
            .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .top)
            .wideGround(nil)
            .followsRequests(sectionActive)
            .onAppear { requests.openArtist(key) }
            .onDisappear { requests.closeArtist(key) }
    }

    @ViewBuilder private func page(_ screen: OutsideArtistScreen) -> some View {
        switch screen {
        case .error(let message, let retry):
            WideFailed(title: String(localized: "Künstler nicht geladen"), line: message, retry: retry) { requests.retryPage(key) }
                .musicPushedChrome()
                .transition(.opacity)
        case .loading: content(nil).transition(.opacity)
        case .loaded(let artist): content(artist).transition(.opacity)
        }
    }

    private func content(_ artist: OutsideArtist?) -> some View {
        WideDetailPage(head: WideDetailHead(text: words(artist), hero: OutsideHero.hero(url: artist?.imageUrl, key: key, loading: artist == nil, person: true), round: true),
                       bottomClearance: bottomClearance, rows: artist?.sections.map(\.title) ?? []) {
            if let artist {
                RequestBlock(key: artist.key, ask: String(localized: "Alle holen"), open: String(localized: "Zum Künstler"),
                             openLibrary: artist.libraryId.map { id in { push(.artist(id: id)) } })
            } else { PageActionsPlaceholder(fields: 0).wideShapes() }
        } content: { width in
            let side = WideMetric.railTile(column: width)
            ZStack(alignment: .topLeading) {
                if let artist { releases(artist, side: side).transition(.opacity) } else {
                    HStack(spacing: Theme.tileSpacing) {
                        ForEach(0 ..< 4, id: \.self) { _ in WideTileShapes(side: side) }
                    }
                    .padding(.top, SwiftlyRailTheme.linkRowHeight + StartMetric.titleToTiles)
                    .wideShapes()
                    .transition(.opacity)
                }
            }
            .frame(maxWidth: .infinity, alignment: .leading)
        }
    }

    private func words(_ artist: OutsideArtist?) -> SleeveText {
        guard let artist else { return SleeveText(bars: .plain) }
        return SleeveText(title: artist.name, facts: artist.libraryId == nil ? String(localized: "Noch nicht in deiner Bibliothek") : artist.line ?? "",
                          titleID: "artist-name")
    }

    private func releases(_ artist: OutsideArtist, side: CGFloat) -> some View {
        VStack(alignment: .leading, spacing: 0) {
            ForEach(artist.sections, id: \.title) { section in
                WideRail(title: section.title) {
                    ForEach(section.items, id: \.key) { item in
                        OutsideTile(key: item.key, kind: item.kind, title: item.title, line: item.year.map { String($0) } ?? item.line, imageUrl: item.imageUrl,
                                    side: side, zoomRow: "artist-" + section.title) {
                            if let route = HolenRoute.route(for: item.key) { push(route) }
                        }
                    }
                }
                .padding(.horizontal, -WideMetric.pageMargin)   // a rail runs out at the page's edge
            }
        }
        .scrollTargetLayout()
    }
}

private extension TrackRow {
    /// Its id for the scroll place.
    var place: String { String(index) }
}

/// **Asked-for music is there**: a card over the floating player for six seconds; with VoiceOver it stays until it is closed.
struct WideArrival: View {
    let push: @MainActor @Sendable (MusicRoute) -> Void
    private let requests = AppCore.shared.session.requests

    private static let size = CGSize(width: 400, height: 76)   // token-lint: allow template: music has arrived
    private static let cover: CGFloat = 52                     // token-lint: allow template: music has arrived
    private static let cross: CGFloat = 16                     // token-lint: allow template: music has arrived

    var body: some View {
        let arrival = requests.isOn ? requests.part.arrivals.first : nil
        ZStack {
            if let arrival {
                card(arrival)
                    .id(arrival.key)
                    .transition(.opacity)
                    .spokenNotice(String(localized: "„\(arrival.title)“ ist da"))
                    .task(id: arrival.key) {
                        try? await Task.sleep(for: .seconds(6))   // token-lint: allow template: music has arrived
                        guard !Task.isCancelled, !UIAccessibility.isVoiceOverRunning else { return }
                        requests.dismissArrival(arrival.key)
                    }
                    // The arrival carries no library id: the album's page knows it.
                    .onAppear { if arrival.key.hasPrefix("album:") { requests.openAlbum(arrival.key) } }
                    .onDisappear { if arrival.key.hasPrefix("album:") { requests.closeAlbum(arrival.key) } }
            }
        }
        .animation(Motion.noticeEase, value: arrival?.key)
    }

    private func card(_ arrival: RequestArrival) -> some View {
        let shape = RoundedRectangle(cornerRadius: SwiftlyCorner.menu, style: .continuous)
        let ink = SwiftlyTokens.Colors.textOnGlass.color
        return HStack(spacing: SwiftlyTokens.Spacing.md) {
            OutsideCover(url: arrival.imageUrl ?? requests.imageUrl(of: arrival.key), side: Self.cover, person: arrival.kind == .artist)
            VStack(alignment: .leading, spacing: 2) {   // token-lint: allow title to line, as the media row
                Text("„\(arrival.title)“ ist da").growing(Theme.listTitleStep)
                Text("Deine Anfrage").growing(Theme.captionDefaultStep)
            }
            .foregroundStyle(ink)
            .lineLimit(1)
            .frame(maxWidth: .infinity, alignment: .leading)
            button(arrival)
            Button { requests.dismissArrival(arrival.key) } label: {
                Image(icon: "xmark", size: Self.cross)
                    .font(.app(size: Self.cross))
                    .foregroundStyle(ink)
                    .frame(width: SwiftlyTokens.Spacing.xl, height: Self.cover)
                    .contentShape(Rectangle().inset(by: -SwiftlyTokens.Spacing.sm))
            }
            .buttonStyle(Theme.PressButton())
            .accessibilityLabel(Text("Schließen"))
        }
        .padding(.horizontal, SwiftlyTokens.Spacing.md)
        .frame(height: Self.size.height)
        .frame(maxWidth: Self.size.width)
        .swiftlyGlass(.menue, in: shape)
        .swiftlyFixedHeightType()
        .accessibilityElement(children: .contain)
    }

    private func shown(_ arrival: RequestArrival) -> OutsideAlbum? {
        if case .loaded(let album) = requests.album(arrival.key) { album } else { nil }
    }

    /// It plays where the library's album is known, else it shows the page.
    @ViewBuilder private func button(_ arrival: RequestArrival) -> some View {
        if arrival.kind != .artist, let id = arrival.libraryId ?? shown(arrival)?.libraryId {
            Button("Abspielen") {
                requests.dismissArrival(arrival.key)
                WidePlay.start(.album(id: id), push: push)
            }
            .buttonStyle(.primary(size: .compact))
            .fixedSize()
        } else if let page = HolenRoute.route(for: arrival.key) {
            Button("Anzeigen") {
                requests.dismissArrival(arrival.key)
                push(page)
            }
            .buttonStyle(.primary(size: .compact))
            .fixedSize()
        }
    }
}
