import SwiftUI
import SwiftlyDesign
import SwiftlyMusicCore

/// **The page of an album or single the library lacks**: every content page's frame (`MusicContentPage`) with "Album holen"
/// where Abspielen stands, and under it where the request is. No heart, no download, no song menu: nothing of it can play
/// yet. Loading, page and failure are the core's one enum.
struct HolenAlbumScreen: View {
    let key: String
    let bottomClearance: CGFloat
    let back: () -> Void

    @Environment(\.musicPush) private var push
    @Environment(\.sectionActive) private var sectionActive
    private let requests = AppCore.shared.session.requests

    var body: some View {
        page
            .requestNotice()
            .followsRequests(sectionActive)
            .onAppear { requests.openAlbum(key) }
            .onDisappear { requests.closeAlbum(key) }
    }

    @ViewBuilder
    private var page: some View {
        switch requests.album(key) {
        case .error(let message, let retry):
            PageFailed(title: String(localized: "Album nicht geladen"), message: message, retry: retry,
                       action: { requests.retryPage(key) }, back: back)
        // One branch, so the songs fade in over their placeholder instead of a new page.
        case .loading, .loaded: content(loaded)
        }
    }

    private var loaded: OutsideAlbum? {
        if case .loaded(let album) = requests.album(key) { return album }
        return nil
    }

    private func content(_ album: OutsideAlbum?) -> some View {
        MusicContentPage(title: album?.title ?? "", hero: OutsideHero.hero(url: album?.imageUrl, key: key, loading: album == nil),
                         bottomClearance: bottomClearance, sleeve: sleeve(album), back: back) {
            if let album {
                RequestBlock(key: album.key, ask: String(localized: "Album holen"), open: String(localized: "Zum Album"),
                             openLibrary: album.libraryId.map { id in { push(.album(id: id)) } }, centred: true)
            } else {
                PageActionsPlaceholder(fields: 0)
            }
        } content: {
            ZStack(alignment: .top) {
                if let album { songs(album).transition(.opacity) } else { TrackRowsPlaceholder().transition(.opacity) }
            }
            .animation(Theme.reveal, value: album == nil)
        }
    }

    private func sleeve(_ album: OutsideAlbum?) -> SleeveText {
        guard let album else { return SleeveText() }
        return SleeveText(title: album.title, line: album.artist,
                          openLine: album.artistKey.map { artist in { push(.outsideArtist(key: artist)) } }, facts: Self.facts(album))
    }

    private func songs(_ album: OutsideAlbum) -> some View {
        // With the whole album on its way a single song is no question.
        let status = requests.status(of: album.key)
        let albumOpen = album.libraryId == nil && (requests.item(album.key)?.canRequest ?? true) && status != .sending
        let discs = Set(album.tracks.map(\.disc)).count > 1
        return LazyVStack(alignment: .leading, spacing: 0) {
            ForEach(Array(album.tracks.enumerated()), id: \.offset) { at, track in
                if discs, at == 0 || album.tracks[at - 1].disc != track.disc {
                    DiscHeading(title: String(localized: "CD \(String(track.disc))"), first: at == 0)
                }
                AlbumTrackLine(number: Int(track.index), title: track.title, duration: track.duration, trailingInset: SongMore.edgeInset) {
                    SongRequest(track: track, albumOpen: albumOpen)
                }
                .accessibilityElement(children: .contain)
            }
        }
        .contentListInset()
    }

    private static func facts(_ album: OutsideAlbum) -> String {
        var parts: [String] = []
        if let label = album.kindLabel { parts.append(label) }
        if let year = album.year { parts.append(String(year)) }
        if !album.tracks.isEmpty { parts.append(String(localized: "\(album.tracks.count) Songs")) }
        return parts.joined(separator: " · ")
    }
}

/// The end of a song's row outside the library: a plus asks for this one song, then the row says where it stands; a check
/// marks what the library already has.
private struct SongRequest: View {
    let track: OutsideTrack
    /// The album itself can still be asked for.
    let albumOpen: Bool
    private let requests = AppCore.shared.session.requests

    var body: some View {
        if track.inLibrary {
            Image(icon: "checkmark", size: 13)   // token-lint: allow glyph as the request mark
                .font(Theme.glyphInline)
                .foregroundStyle(Theme.fontVeryQuiet)
                .frame(width: SwiftlyTokens.Size.controlHeight, height: SwiftlyTokens.Size.controlHeight)
                .accessibilityLabel(Text("In deiner Bibliothek"))
        } else if let key = track.key {
            let item = requests.item(key)
            let status = item?.status ?? .idle
            if status != .idle || albumOpen {
                Button {
                    SwiftlyHaptics.tap(.light)
                    requests.request(key)
                } label: {
                    RequestMark(status: status)
                        .fixedSize()
                        .frame(minWidth: SwiftlyTokens.Size.controlHeight, minHeight: SwiftlyTokens.Size.controlHeight)
                        .contentShape(Rectangle())
                }
                .buttonStyle(Theme.PressButton())
                .disabled(!(item?.canRequest ?? true))
                .accessibilityLabel(Text(verbatim: "\(track.title), \(status == .idle ? requests.part.requestLabel : item?.label ?? "")"))
                .accessibilityHint(Text(verbatim: item?.detail ?? ""))
                .accessibilityIdentifier("holen-song-\(track.index)")
            }
        }
    }
}

/// The head picture of something outside the library.
@MainActor
enum OutsideHero {
    /// The Engine lends the picture: the cache gets the header it wants before the page draws it.
    static func hero(url: String?, key: String, loading: Bool, person: Bool = false) -> PageHero {
        if loading { return PageHero(kind: .loading) }
        guard let url, let address = URL(string: url) else { return PageHero(tintKey: key, symbol: person ? NoCover.person : NoCover.music) }
        if let auth = AppCore.shared.session.requests.imageAuth(for: url) { ImageCache.shared.lend(auth, to: address) }
        return PageHero(images: ImageUrls(px120: nil, px300: nil, px600: url, px1000: nil, px1200: nil), tintKey: key)
    }
}

/// The button that asks for an album or an artist, and where the request stands: ask, take back, ask again, or only the
/// state while it comes in. In the library the button opens the library's own page.
struct RequestBlock: View {
    let key: String
    let ask: String
    let open: String
    let openLibrary: (() -> Void)?
    /// Under a framed cover the state stands in the middle like the lines above it.
    var centred = false
    /// iPad and Mac: fainter at the limit, and only a no or a failure gets a sentence.
    @Environment(\.wide) private var wide
    private let requests = AppCore.shared.session.requests

    /// The account's own request that may still be taken back.
    private var withdrawable: RequestRow? {
        guard case .loaded(let mine, _) = requests.part.lists else { return nil }
        return mine.first { $0.key == key && $0.canWithdraw }
    }

    var body: some View {
        let item = requests.item(key)
        let status = item?.status ?? .idle
        VStack(alignment: centred ? .center : .leading, spacing: SwiftlyTokens.Spacing.md) {
            if let openLibrary {
                Button(open, action: openLibrary).buttonStyle(.primary())
            } else {
                switch status {
                case .idle, .sending:
                    Button(ask) { send() }.buttonStyle(.primary(loading: status == .sending))
                        .disabled(status == .sending)
                        .accessibilityIdentifier("holen-button")
                case .quotaReached:
                    // The white button at half strength: seen, but not to press.
                    Button(ask) {}.buttonStyle(.primary()).allowsHitTesting(false)
                        .opacity(wide ? SwiftlyTokens.State.disabledOpacity : 0.5)   // token-lint: allow template Fehlendes Album Limit
                        .accessibilityHint(Text(verbatim: item?.detail ?? item?.label ?? ""))
                        .accessibilityRemoveTraits(.isButton)
                case .declined, .failed:
                    if item?.canRequest ?? true {
                        Button("Nochmal anfragen") { send() }.buttonStyle(.primary())
                            .accessibilityIdentifier("holen-button")
                    }
                default:
                    if let row = withdrawable {
                        Button(requests.part.withdrawLabel) { SwiftlyHaptics.tap(.light); requests.withdraw(id: row.id) }
                            .buttonStyle(.secondary())
                            .disabled(row.busy)
                            .accessibilityIdentifier("holen-withdraw")
                    }
                }
                state(item, status)
            }
        }
        .frame(maxWidth: .infinity, alignment: centred ? .center : .leading)
        .multilineTextAlignment(centred ? .center : .leading)
        .animation(Motion.noticeMove, value: status)
    }

    private func send() {
        SwiftlyHaptics.tap(.light)
        requests.request(key)
    }

    @ViewBuilder
    private func state(_ item: RequestItemState?, _ status: RequestStatus) -> some View {
        switch status {
        case .idle, .sending: EmptyView()
        case .quotaReached:
            if let item { sentence(item.detail ?? item.label, colour: Theme.warning) }
        default:
            if let item {
                RequestMark(status: status, words: item.label).accessibilityHidden(false).accessibilityLabel(Text(verbatim: item.label))
                    .padding(.top, SwiftlyTokens.Spacing.sm)
                if let detail = item.detail, !wide || Self.refused(status) { sentence(detail, colour: Theme.fontQuiet) }
            }
        }
    }

    private static func refused(_ status: RequestStatus) -> Bool {
        switch status {
        case .declined, .failed: true
        default: false
        }
    }

    private func sentence(_ text: String, colour: Color) -> some View {
        Text(verbatim: text).growing(Theme.captionDefaultStep).foregroundStyle(colour).fixedSize(horizontal: false, vertical: true)
    }
}
