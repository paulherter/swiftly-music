import SwiftUI
import SwiftlyDesign
import SwiftlyMusicCore

// What the library lacks, on Apple TV: the pages of an album and of an artist, built as the ones of the library, with the
// button that asks for them where Play stands. Everything they say comes from the core's requests.

// MARK: - An album

struct MusicTVOutsideAlbum: View {
    let key: String
    let playing: PlayerNowPlaying
    let door: MusicTVDoor
    @State private var art = MusicTVCover()
    @FocusState private var focus: Place?
    @State private var last: Place?
    @Environment(\.musicPush) private var push
    private let requests = AppCore.shared.session.requests

    enum Place: Hashable {
        case ask
        case song(Int)
    }

    private var loaded: OutsideAlbum? { if case .loaded(let album) = requests.album(key) { album } else { nil } }
    private var failed: Bool { if case .error = requests.album(key) { true } else { false } }

    var body: some View {
        let album = loaded
        ZStack(alignment: .topLeading) {
            MusicTVPageGround(look: art.look)
            if case .error(let words, let retry) = requests.album(key) {
                MusicTVStatus(mode: .error, symbol: "wifi.exclamationmark", title: String(localized: "Album nicht geladen"), text: words, button: retry) { requests.retryPage(key) }
            } else {
                // One column for loading and loaded: the focus stays on the same button.
                MusicTVRecord(art: art, title: album?.title, line: album?.artist, facts: album.map(Self.facts)) {
                    MusicTVRequestAction(key: key, title: album?.title, ask: String(localized: "Album holen"), open: String(localized: "Zum Album"),
                                         openLibrary: album?.libraryId.map { id in { push(.album(id: id)) } }, focus: $focus, place: .ask)
                } words: {}
                if let album {
                    MusicTVOutsideSongs(tracks: album.tracks, focus: $focus).transition(.opacity)
                } else {
                    MusicTVAlbumSongsPlaceholder().transition(.opacity)
                }
            }
            MusicTVCornerPill(playing: playing, door: door)
        }
        .musicTVPage()
        .animation(Theme.motion(SwiftlyMotion.standard), value: album == nil)
        .defaultFocus($focus, last ?? .ask, priority: .userInitiated)
        .onChange(of: focus) { _, now in if let now { last = now } }
        .tvFocusGuard("outside album", key: album == nil)
        .musicTVRefocus(failed: failed, free: { focus == nil }) { focus = .ask }
        .followsRequests(true)
        .onAppear { requests.openAlbum(key) }
        .onDisappear { requests.closeAlbum(key) }
        .task(id: MusicTVLentPicture(known: album != nil, url: album?.imageUrl)) {
            guard let album else { return }
            await art.load(ImageUrls.lent(album.imageUrl))
        }
    }

    private static func facts(_ album: OutsideAlbum) -> String {
        [album.kindLabel, album.year.map { String($0) }, album.tracks.isEmpty ? nil : String(localized: "\(album.tracks.count) Songs")]
            .compactMap { $0 }.joined(separator: " · ")
    }
}

/// The songs to read: nothing of them can play. Only a list that runs on takes the focus, or its end could not be reached.
private struct MusicTVOutsideSongs: View {
    let tracks: [OutsideTrack]
    @FocusState.Binding var focus: MusicTVOutsideAlbum.Place?

    var body: some View {
        let discs = Set(tracks.map(\.disc)).count
        let fade = MusicTVListFade(top: MusicTVSpec.songTop, row: MusicTVSpec.songPitch, count: tracks.count,
                                   extra: MusicTVDiscHeading.room(discs > 1 ? discs : 0))
        ScrollView(.vertical) {
            LazyVStack(alignment: .leading, spacing: 0) {
                ForEach(Array(tracks.enumerated()), id: \.offset) { at, track in
                    if discs > 1, at == 0 || tracks[at - 1].disc != track.disc {
                        MusicTVDiscHeading(title: String(localized: "CD \(String(track.disc))"), first: at == 0)
                    }
                    MusicTVSongRow(outside: track)
                        .background {
                            if focus == .song(at) {
                                RoundedRectangle(cornerRadius: SwiftlyTVLook.row, style: .continuous).fill(SwiftlyTokens.Colors.baseWhite.color.opacity(SwiftlyTVLook.tabOpen))
                            }
                        }
                        .focusable(fade.runsOn)
                        .focused($focus, equals: .song(at))
                        .frame(height: MusicTVSpec.songPitch, alignment: .top)
                }
            }
        }
        .scrollIndicators(.hidden)
        .scrollDisabled(!fade.runsOn)
        .contentMargins(.top, MusicTVSpec.listFadeTop, for: .scrollContent)
        .contentMargins(.bottom, fade.runsOn ? fade.bottom : SwiftlyTokens.TV.Spacing.xl, for: .scrollContent)
        .mask { fade }
        .frame(width: MusicTVSpec.columnWidth)
        .padding(.top, MusicTVSpec.songTop - MusicTVSpec.listFadeTop)
        .focusSection()   // before the padding: a section reaching under the left column would take its presses
        .padding(.leading, MusicTVSpec.columnLeading)
    }
}

// MARK: - An artist

struct MusicTVOutsideArtist: View {
    let key: String
    let playing: PlayerNowPlaying
    let door: MusicTVDoor
    @State private var art = MusicTVCover()
    /// The page has put the focus on its button once.
    @State private var started = false
    /// The rows have left their beginning: they stand where the pill is.
    @State private var scrolled = false
    @FocusState private var focus: Place?
    @State private var last: Place?
    @Environment(\.musicPush) private var push
    private let requests = AppCore.shared.session.requests

    enum Place: Hashable {
        case ask
        case tile(row: String, id: String)
    }

    private var screen: OutsideArtistScreen { requests.part.artists.first { $0.key == key }?.screen ?? .loading }
    private var loaded: OutsideArtist? { if case .loaded(let artist) = screen { artist } else { nil } }
    private var failed: Bool { if case .error = screen { true } else { false } }

    var body: some View {
        let artist = loaded
        ZStack(alignment: .topLeading) {
            MusicTVPageGround(look: art.look)
            if case .error(let words, let retry) = screen {
                MusicTVStatus(mode: .error, symbol: "wifi.exclamationmark", title: String(localized: "Künstler nicht geladen"), text: words, button: retry) { requests.retryPage(key) }
            } else {
                MusicTVRecord(art: art, kind: .person, title: artist?.name, facts: artist.map(Self.facts)) {
                    MusicTVRequestAction(key: key, title: artist?.name, ask: String(localized: "Alle holen"), open: String(localized: "Zum Künstler"),
                                         openLibrary: artist?.libraryId.map { id in { push(.artist(id: id)) } }, focus: $focus, place: .ask)
                } words: {}
                if let artist { releases(artist).transition(.opacity) } else { MusicTVRailsPlaceholder().transition(.opacity) }
            }
            MusicTVCornerPill(playing: playing, door: door)
                .opacity(scrolled ? 0 : 1)
                .disabled(scrolled)
                .accessibilityHidden(scrolled)
                .animation(Theme.motion(SwiftlyMotion.standard), value: scrolled)
        }
        .musicTVPage()
        .animation(Theme.motion(SwiftlyMotion.standard), value: artist == nil)
        .defaultFocus($focus, last ?? .ask, priority: .userInitiated)
        .onChange(of: focus) { _, now in if let now { last = now } }
        .tvFocusGuard("outside artist", key: artist == nil)
        // tvOS goes to the first tile when the rows arrive; the page starts on its button.
        .onChange(of: artist == nil, initial: true) { _, waits in
            guard !waits, !started else { return }
            started = true
            Task { @MainActor in await swiftlyTakeFocus(free: { focus != .ask }) { focus = .ask } }
        }
        .musicTVRefocus(failed: failed, free: { focus == nil }) { focus = .ask }
        .followsRequests(true)
        .onAppear { requests.openArtist(key) }
        .onDisappear { requests.closeArtist(key) }
        .task(id: MusicTVLentPicture(known: artist != nil, url: artist?.imageUrl)) {
            guard let artist else { return }
            await art.load(ImageUrls.lent(artist.imageUrl))
        }
    }

    private static func facts(_ artist: OutsideArtist) -> String {
        artist.libraryId == nil ? String(localized: "Noch nicht in deiner Bibliothek") : artist.line ?? ""
    }

    /// The block that holds the focus.
    private func block(_ artist: OutsideArtist) -> Int? {
        if case .tile(let row, _) = focus { artist.sections.firstIndex { $0.title == row } } else { nil }
    }

    private func releases(_ artist: OutsideArtist) -> some View {
        MusicTVShelf(heights: artist.sections.map { _ in MusicTVSpec.railBlock }, top: MusicTVSpec.artistShelfTop, at: block(artist), scrolled: { scrolled = $0 }) {
            ForEach(artist.sections, id: \.title) { section in
                MusicTVRail(title: section.title, entries: section.items.map { MusicTVEntry($0, year: true).lent() }, focus: $focus,
                            mark: { Place.tile(row: section.title, id: $0) }, growth: MusicTVSpec.railGrowth + MusicTVSpec.columnHead)
            }
        }
        .frame(width: Theme.screenWidth - MusicTVSpec.columnLeading + MusicTVSpec.railGrowth)
        .focusSection()
        .padding(.leading, MusicTVSpec.columnLeading - MusicTVSpec.railGrowth)
    }
}

/// Two rows of tiles on their way beside a photo.
private struct MusicTVRailsPlaceholder: View {
    var body: some View {
        MusicTVLate {
            VStack(alignment: .leading, spacing: 0) {
                ForEach(0 ..< 2, id: \.self) { _ in
                    VStack(alignment: .leading, spacing: 0) {
                        MusicTVWaitBar(MusicTVSpec.startHeadingBar).frame(height: MusicTVSpec.railTitle, alignment: .top)
                        HStack(spacing: MusicTVSpec.railTileGap) {
                            ForEach(0 ..< 4, id: \.self) { _ in
                                SwiftlySkeleton(corner: MusicTVSpec.tileCorner).frame(width: MusicTVSpec.tile, height: MusicTVSpec.tile)
                            }
                        }
                    }
                    .frame(height: MusicTVSpec.railBlock, alignment: .top)
                }
            }
        }
        .padding(.leading, MusicTVSpec.columnLeading + MusicTVSpec.columnHead)
        .padding(.top, MusicTVSpec.artistShelfTop)
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(Text("Lädt"))
    }
}

// MARK: - The button

/// **The one button of these pages, and where the request stands**: ask, take back, ask again, or only the state while it comes
/// in. Once the library has it the button leads there. Whatever stands here holds the focus, a state without a button too.
struct MusicTVRequestAction<Place: Hashable>: View {
    let key: String
    /// `nil` while the page loads: the button stands already and waits.
    let title: String?
    let ask: String
    let open: String
    let openLibrary: (() -> Void)?
    @FocusState.Binding var focus: Place?
    let place: Place

    /// The request the question on the screen is about.
    @State private var asked: String?
    @State private var asks = false
    private let requests = AppCore.shared.session.requests

    private enum Act: Equatable { case library, ask, limit, again, withdraw(id: String), none }

    private var act: Act {
        if openLibrary != nil { return .library }
        let item = requests.item(key)
        switch item?.status ?? .idle {
        case .idle, .sending: return .ask
        case .quotaReached: return .limit
        case .declined, .failed: return item?.canRequest ?? true ? .again : .none
        default:
            // Only the account's own request can be taken back.
            guard case .loaded(let mine, _) = requests.part.lists, let row = mine.first(where: { $0.key == key && $0.canWithdraw }) else { return .none }
            return .withdraw(id: row.id)
        }
    }

    private var busy: Bool {
        if requests.status(of: key) == .sending { return true }
        guard case .withdraw(let id) = act, case .loaded(let mine, _) = requests.part.lists else { return false }
        return mine.first { $0.id == id }?.busy ?? false
    }

    var body: some View {
        let act = act
        let item = requests.item(key)
        VStack(spacing: SwiftlyTokens.TV.Spacing.md) {
            if act == .none {
                mark(item).frame(height: MusicTVSpec.playHeight).focusable().focused($focus, equals: place)
            } else {
                Button { press(act) } label: { Text(verbatim: word(act)).lineLimit(1) }
                    .buttonStyle(.musicTVAsk(loading: busy))
                    .focused($focus, equals: place)
                    .opacity(act == .limit ? MusicTVSpec.idleButton : 1)
                    .accessibilityHint(Text(verbatim: act == .limit ? "" : item?.detail ?? ""))
                switch act {
                case .withdraw, .again: mark(item)
                case .limit:
                    Text(verbatim: item?.detail ?? item?.label ?? "")
                        .font(MusicTVType.meta)
                        .foregroundStyle(Theme.warning)
                        .multilineTextAlignment(.center)
                        .lineLimit(2)
                default: EmptyView()
                }
            }
        }
        // The button and the state alone are two things: whichever comes takes over the focus.
        .onChange(of: act == .none) { _, _ in
            Task { @MainActor in await swiftlyTakeFocus(free: { focus == nil && !asks }) { focus = place } }
        }
        .background {
            Color.clear.musicTVCover(opened: $asks) {
                MusicTVPanelQuestion(title: String(localized: "„\(title ?? "")“ zurückziehen?"), confirm: requests.part.withdrawLabel, cancel: { asks = false }) {
                    asks = false
                    if let asked { requests.withdraw(id: asked) }
                }
            }
        }
    }

    @ViewBuilder private func mark(_ item: RequestItemState?) -> some View {
        if let item { MusicTVRequestMark(status: item.status, words: item.label) }
    }

    private func word(_ act: Act) -> String {
        switch act {
        case .library: open
        case .ask, .limit: ask
        case .again: String(localized: "Nochmal anfragen")
        case .withdraw: requests.part.withdrawLabel
        case .none: ""
        }
    }

    private func press(_ act: Act) {
        guard title != nil, !busy else { return }
        switch act {
        case .library: openLibrary?()
        case .ask, .again: requests.request(key)
        case .withdraw(let id): asked = id; asks = true
        case .limit, .none: break
        }
    }
}

struct MusicTVLentPicture: Equatable {
    let known: Bool
    let url: String?
}

extension ImageUrls {
    /// A picture of the Engine for a sleeve; the cache gets the header it wants.
    @MainActor static func lent(_ url: String?) -> ImageUrls? {
        guard let url else { return nil }
        let images = ImageUrls(px120: nil, px300: nil, px600: url, px1000: nil, px1200: nil)
        images.lend(AppCore.shared.session.requests.imageAuth(for: url))
        return images
    }
}
