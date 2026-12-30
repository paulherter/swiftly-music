import Observation
import SwiftUI
import SwiftlyDesign
import SwiftlyMusicCore
import UIKit

/// The places of the top bar.
enum MusicTVRegion: Int, CaseIterable, Identifiable {
    case start, library, search
    var id: Int { rawValue }

    var name: LocalizedStringKey {
        switch self {
        case .start: "Start"
        case .library: "Bibliothek"
        case .search: "Suche"
        }
    }

    /// The Player's tab drawings: the outline at rest, the filled twin on the open tab. The shelf has no filled twin.
    func glyph(selected: Bool) -> Image {
        switch self {
        case .start: Image(selected ? "icon.tab-home.fill" : "icon.tab-home")
        case .library: Image(icon: "books.vertical")
        case .search: Image(selected ? "icon.tab-search.fill" : "icon.tab-search")
        }
    }
}

extension EnvironmentValues {
    /// Whether the place around a view is the one in front (Start stays alive behind the others).
    @Entry var sectionActive = true
}

/// **Whether the big player stands over the pages.** One object, so the pill opens it from every page and gets the focus back.
@MainActor
@Observable
final class MusicTVDoor {
    var isOpen = false { didSet { if oldValue != isOpen { turned() } } }
    /// The player is on its way out: drawn on until its cover is back in the pill, but out of the remote's reach.
    private(set) var goes = false
    var stands: Bool { isOpen || goes }
    /// The pill's cover is the big one now. With less motion nothing travels back, so the pill has it again at once.
    var takesCover: Bool { isOpen || goes && !Theme.motionReduced }
    /// Where the small cover of the pill is on the screen; the big one comes out of it and goes back into it. `nil`: no pill.
    var pill: CGRect?
    /// The pill this place was measured at: the bar's and a page's own can both be there.
    @ObservationIgnored var pillOwner: UUID?
    @ObservationIgnored private var turns = 0
    /// The player was left for a page: the pill must not take the focus back.
    @ObservationIgnored private(set) var left = false

    /// The profile and its settings stand over the pages. Its picture is on every page, so it opens from each of them.
    var profile = false

    func open() { left = false; isOpen = true }
    func leave() { left = true; isOpen = false }

    private func turned() {
        turns += 1
        goes = !isOpen
        guard goes else { return }
        let turn = turns
        Task { @MainActor in
            try? await Task.sleep(for: MusicTVSpec.doorCloses)
            if turn == turns { goes = false }
        }
    }
}

/// **The app after the sign-in**: the bar with its three places, the pages that open on top, the big player over all of it.
/// Menu closes one layer at a time: panel, player, page, then a place back to Start, and from Start the app.
struct MusicTVHome: View {
    let session: MusicSession
    let playing: PlayerNowPlaying
    @State private var section = MusicTVRegion.start
    @State private var path: [MusicRoute] = []
    @State private var handover = MusicTVHandover()
    @State private var returns = 0
    @State private var door = MusicTVDoor()
    /// What waits until the settings are gone (the last sign-out takes this page away with it).
    @State private var afterProfile: (() -> Void)?

    var body: some View {
        // The player is a sibling, not a cover: it grows over the pages, and they are out of the remote's reach meanwhile.
        ZStack {
            pages
                .disabled(door.isOpen)
                .accessibilityHidden(door.isOpen)
            if door.stands {
                // It comes and goes by itself (`MusicTVPlayerStage.shown`).
                MusicTVPlayer(playing: playing, door: door, push: leave(for:))
                    .musicMenuSheetLook()
                    .disabled(!door.isOpen)
                    .accessibilityHidden(!door.isOpen)
                    .transition(.identity)
                    .zIndex(1)
            }
        }
        .tvFocusGuard("player door", key: door.isOpen)
        .onChange(of: MusicTVShelfPress.shared.wish, initial: true) { _, wish in if let wish { take(wish) } }
        // The network is back: covers and pages that failed ask again.
        .onChange(of: session.online) { _, online in if online { ServerReturn.shared.happened() } }
        #if DEBUG
        .task { await MusicProofWatch.run() }
        .task {
            await MusicTVProof.run(session, .init(place: { section = $0 }, push: { open($0) }, profile: { door.profile = true }, player: { door.open() }))
        }
        #endif
    }

    /// Everything but the player.
    private var pages: some View {
        @Bindable var play = MusicTVPlay.shared
        @Bindable var door = door
        return NavigationStack(path: Binding(get: { path }, set: { go(to: $0) })) {
            ZStack(alignment: .top) {
                MusicTVBackdropLayer()
                // The places pass over into each other; ground and bar stand.
                ZStack(alignment: .top) {
                    // Start stays alive behind the other places, so its rows and its focus are where they were.
                    MusicTVStart(model: session.start, front: section == .start && path.isEmpty && !door.isOpen)
                        .modifier(MusicTVShown(section == .start))
                        .environment(\.sectionActive, section == .start)
                    if section != .start { place(section) }
                }
                .animation(Theme.pagesSwitch, value: section)
                // Winter's snow over the three places, held while the player covers them.
                .snowFall(active: path.isEmpty)
                .environment(\.snowHeld, door.isOpen)
                MusicTVBar(section: $section, playing: playing, door: door)
            }
            .background(Theme.reason.ignoresSafeArea())
            .onExitCommand(perform: section == .start ? nil : { section = .start })
            .navigationDestination(for: MusicRoute.self) { page($0) }
        }
        .musicWays(push: { open($0) })
        .environment(\.musicTVReturns, returns)
        .overlay { MusicTVHandoverLayer(handover: handover) }
        .overlay(alignment: .top) { MusicTVNotice(playing: playing, top: path.isEmpty ? MusicTVSpec.placeNoticeTop : MusicTVSpec.pageNoticeTop) }
        .overlay(alignment: .bottomTrailing) { MusicTVArrival(front: !door.isOpen) }
        .background {
            Color.clear.fullScreenCover(isPresented: $door.profile, onDismiss: {
                afterProfile?()
                afterProfile = nil
            }) {
                MusicTVSettings(session: session, playing: playing) { then in
                    afterProfile = then
                    door.profile = false
                } home: {
                    go(to: [], fades: false)
                    section = .start
                }
            }
        }
        // A page of the account that was left has nothing behind it any more.
        .onChange(of: session.accounts.rows.first(where: \.active)?.key) { was, now in
            if was != nil, now != nil { go(to: [], fades: false) }
        }
        .background { MusicTVPlaylistPick(model: session.playlistEditModel(), front: !door.isOpen) }
        .followsPlaylistEdits(session.playlistEditModel())
        .background { Color.clear.swiftlySheet(opened: $play.asks) { MusicTVAsk(asking: play.asking, opened: $play.asks) } }
        .musicMenuSheetLook()
        .tvFocusGuard("music", key: section)
    }

    // MARK: Ways

    /// A cover of the Top Shelf was pressed: its page comes to the front, or its music starts.
    private func take(_ wish: MusicTVShelfPress.Wish) {
        MusicTVShelfPress.shared.wish = nil
        door.profile = false
        if wish.way == .play {
            MusicTVPlay.shared.play(wish.target, push: open)
        } else if let route = wish.target.route, MusicTVPlay.hasPage(route) {
            if door.isOpen { leave(for: route) } else { open(route) }
        }
    }

    /// Opens a page over the one that stands.
    private func open(_ route: MusicRoute) {
        guard path.last != route else { return }
        go(to: path + [route])
    }

    /// Every change of the pages, forth and back: the change is instant, so the focus is on the new page at once, and a still
    /// of the page left behind fades off it. The system's own change moves the ground along and dips in brightness.
    private func go(to new: [MusicRoute], fades: Bool = true) {
        guard new != path else { return }
        if fades { handover.hold() }
        // The transaction alone is not enough: the tvOS stack changes its pages through UIKit.
        UIView.setAnimationsEnabled(false)
        var without = Transaction()
        without.disablesAnimations = true
        withTransaction(without) { path = new }
        DispatchQueue.main.async { UIView.setAnimationsEnabled(true) }
        if new.isEmpty { returns += 1 }
    }

    /// From the player to a page: the page stands before the player goes off it, so the player's fade is the only one.
    private func leave(for route: MusicRoute) {
        guard path.last != route else { return door.leave() }
        go(to: path + [route], fades: false)
        DispatchQueue.main.async { door.leave() }
    }

    /// Bibliothek and Suche are made when they open; their models stay the session's, so place, order and word are kept.
    @ViewBuilder private func place(_ region: MusicTVRegion) -> some View {
        switch region {
        case .start: EmptyView()
        case .library: MusicTVLibrary(model: session.libraryModel(), session: session).transition(.musicTVShown)
        case .search: MusicTVSearch(model: session.searchModel(), session: session) { section = .start }.transition(.musicTVShown)
        }
    }

    /// The pages on the stack; a page that comes also gets its line in `MusicTVPlay.hasPage`.
    @ViewBuilder private func page(_ route: MusicRoute) -> some View {
        switch route {
        case .album(let id): MusicTVAlbum(albumId: id, session: session, playing: playing, door: door).id(id)
        case .playlist(let id): tracks(.playlist(id), route)
        case .favourites: tracks(.playlist(nil), route)
        case .mix(let target): tracks(.mix(target), route)
        case .artistTop(let id, let name): tracks(.artistTop(id: id, name: name), route)
        case .artist(let id): MusicTVArtist(artistId: id, session: session, playing: playing, door: door).id(route)
        case .genre(let name): MusicTVGenre(genre: name, session: session, playing: playing, door: door).id(route)
        case .rail(let kind): MusicTVRailAll(make: { session.railListModel(kind: kind) }, playing: playing, door: door).id(route)
        case .artistAlbums(let id): MusicTVRailAll(make: { session.artistAlbumsListModel(artistId: id) }, playing: playing, door: door).id(route)
        case .outsideAlbum(let key): MusicTVOutsideAlbum(key: key, playing: playing, door: door).id(route)
        case .outsideArtist(let key): MusicTVOutsideArtist(key: key, playing: playing, door: door).id(route)
        case .fetching: MusicTVRequests(playing: playing, door: door)
        // Nothing on Apple TV pushes these.
        case .settings, .downloaded, .approvals, .audiobooks, .audiobook: EmptyView()
        }
    }

    private func tracks(_ source: MusicTVTracks.Source, _ route: MusicRoute) -> some View {
        MusicTVTracks(source: source, session: session, playing: playing, door: door).id(route)
    }
}

// MARK: - Asking for what is missing

/// The panel for something the library lacks: "Anfragen", or how the request stands.
private struct MusicTVAsk: View {
    let asking: MusicTVPlay.Asking?
    @Binding var opened: Bool

    var body: some View {
        let requests = AppCore.shared.session.requests
        let item = asking.flatMap { requests.item($0.key) }
        let title = [asking?.title, item?.status == .idle ? nil : item?.label].compactMap { $0 }.filter { !$0.isEmpty }.joined(separator: " · ")
        MusicTVMenu(opened: $opened, title: Text(verbatim: title), rows: item?.canRequest == false ? [] : [
            MusicTVMenuRow(symbol: "plus", title: Text(verbatim: requests.part.requestLabel)) { asking?.send() },
        ])
    }
}

// MARK: - Top bar

/// **The Player's top bar with Music's places**: the same tabs, heights and edges (`HeaderBar`); right what plays and who listens.
private struct MusicTVBar: View {
    @Binding var section: MusicTVRegion
    let playing: PlayerNowPlaying
    let door: MusicTVDoor
    @FocusState private var atTab: MusicTVRegion?

    var body: some View {
        HStack(spacing: SwiftlyTokens.TV.Spacing.xl) {
            HStack(spacing: 0) {
                ForEach(MusicTVRegion.allCases) { region in
                    Button { section = region } label: {
                        HStack(spacing: SwiftlyTVLook.tabGap) {
                            TVTabGlyph(image: region.glyph(selected: section == region), open: section == region)
                            Text(region.name)
                        }
                    }
                    .buttonStyle(.tvTopTab(selected: section == region))
                    .focused($atTab, equals: region)
                }
            }
            .swiftlyTVBar()
            .focusSection()
            // Focus entering the bar lands on the open tab; the click switches, not the focus (as in the Player).
            .defaultFocus($atTab, section)

            Spacer(minLength: 0)

            MusicTVPillAndProfile(playing: playing, door: door).focusSection()
        }
        .padding(.horizontal, Theme.edgePage)
        .frame(height: SwiftlyTVLook.barHeight)
        .padding(.top, Theme.barTop)
        .ignoresSafeArea(edges: [.top, .horizontal])
    }
}

/// **What plays and who listens**, the right end of the bar and of every page: one row, so nothing moves from page to page.
struct MusicTVPillAndProfile: View {
    let playing: PlayerNowPlaying
    let door: MusicTVDoor
    @FocusState private var focused: Bool
    /// The profile was opened from this picture, not from another page's.
    @State private var opened = false
    private var account: AccountRow? { AppCore.shared.session.accounts.rows.first(where: \.active) }

    var body: some View {
        HStack(spacing: MusicTVSpec.pillGap) {
            MusicTVPillPlace(playing: playing, door: door)
            Button {
                opened = true
                door.profile = true
            } label: {
                SwiftlyAvatar(name: account?.userName ?? "?", image: account?.imageUrl.flatMap(URL.init(string:)),
                              size: SwiftlyChipTheme.tvTabHeight, ring: Theme.margin)
                    .id(account?.key)
            }
            .buttonStyle(ProfileStyle())
            .focused($focused)
            .accessibilityLabel(Text("Profil und Einstellungen"))
        }
        .onChange(of: door.profile) { _, open in
            guard !open, opened else { return }
            opened = false
            // Back lands here, not on the place the page starts with.
            Task { @MainActor in await swiftlyTakeFocus(free: { !focused && !door.isOpen && !door.profile }) { focused = true } }
        }
    }
}

/// **Where the pill stands**: only while something plays. After the player closes it holds the focus again.
struct MusicTVPillPlace: View {
    let playing: PlayerNowPlaying
    let door: MusicTVDoor
    @FocusState private var focused: Bool
    @State private var opened = false
    @State private var id = UUID()
    @State private var place: CGRect?

    var body: some View {
        Group {
            if let now = playing.source {
                MusicTVNowPill(now: now, hollow: door.takesCover && door.pillOwner == id) {
                    opened = true
                    own()
                    door.open()
                } moved: { rect in
                    place = rect
                    if door.pillOwner == id { door.pill = rect }
                }
                    .focused($focused)
                    .onAppear(perform: own)
                    .transition(.opacity)
            }
        }
        .animation(Theme.motion(SwiftlyMotion.standard), value: playing.source == nil)
        .onDisappear { if door.pillOwner == id { door.pillOwner = nil; door.pill = nil } }
        .onChange(of: door.isOpen) { _, open in
            guard !open, opened else { return }
            opened = false
            guard !door.left else { return }
            focused = true   // at once, before the page picks a place of its own
            Task { @MainActor in await swiftlyTakeFocus(free: { !focused && !door.isOpen }) { focused = true } }
        }
    }

    private func own() {
        door.pillOwner = id
        door.pill = place
    }
}

// MARK: - Notice

/// **The one place for short notices**, one at a time: why nothing plays, what a device says, a request that did not go
/// through, what became of a playlist. In the core's words, for a moment at the top; nothing here takes the focus.
struct MusicTVNotice: View {
    let playing: PlayerNowPlaying
    let top: CGFloat

    private struct Note {
        let words: String
        let seen: () -> Void
    }

    private var note: Note? {
        let session = AppCore.shared.session
        if let words = MusicTVPlay.shared.problem ?? playing.source?.problem {
            return Note(words: words) {
                MusicTVPlay.shared.problem = nil
                playing.source?.onProblemSeen()
            }
        }
        if let connect = session.connect, let notice = connect.notice {
            return Note(words: MusicTVConnectWords.words(notice, here: connect.output.state == .thisDevice)) { connect.dismissNotice() }
        }
        if let words = session.requests.part.notice { return Note(words: words) { session.requests.dismissNotice() } }
        let edits = session.playlistEditModel()
        if let toast = edits.toast { return Note(words: toast.message) { edits.dismissToast() } }
        return nil
    }

    var body: some View {
        let note = note
        ZStack {
            if let note {
                SwiftlyToast(text: note.words, tone: .calm, close: note.seen)
                    .padding(.top, top)
                    .transition(.opacity)
            }
        }
        .animation(Theme.motion(SwiftlyMotion.standard), value: note?.words)
        .allowsHitTesting(false)
        .environment(\.swiftlyToastLook, MusicPartsA.toastLook)
    }
}
