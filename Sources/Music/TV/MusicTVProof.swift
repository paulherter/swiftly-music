#if DEBUG
import Foundation
import SwiftlyDesign
import SwiftlyMusicCore

/// DEBUG only: scripted simulator runs, because a headless run has no remote. The words are the phone's (`MusicProof`):
/// `MUSIC_PROOF_SIGNIN "<url>|<name>|<password>"` signs in, `-MusicProofTab library|search`, `-MusicProofCapsule <capsule>`,
/// `-MusicProofSearch <word>`, `-MusicProofRoute album|artist|playlist|favourites|genre|mix|rail` (`-MusicProofPick <n>` skips n),
/// `-MusicProofSettings 1` opens the profile, `-MusicProofPlay 1` plays the first album after the skipped
/// ones, `-MusicProofPlayer 1` then opens the player.
@MainActor
enum MusicTVProof {
    struct Hands {
        let place: (MusicTVRegion) -> Void
        let push: @MainActor (MusicRoute) -> Void
        let profile: () -> Void
        let player: () -> Void
    }

    private static let defaults = UserDefaults.standard
    private static func word(_ key: String) -> String? { defaults.string(forKey: "MusicProof" + key) }

    /// Waits at most 30 seconds for `ready`.
    private static func wait(_ ready: () -> Bool) async {
        for _ in 0 ..< 150 where !ready() { try? await Task.sleep(for: .milliseconds(200)) }
    }

    /// `-MusicProofMenu 1`: the page opens its "Mehr" once it stands.
    static func opensMenu() async -> Bool {
        guard word("Menu") != nil else { return false }
        try? await Task.sleep(for: .seconds(4))
        return !Task.isCancelled
    }

    /// `-MusicProofWho 1`: "Wer hört?" stands at launch with three made-up faces beside the account of the test server.
    static var asksWho: Bool { word("Who") != nil }
    static var faces: [SwiftlySwitcherPerson] {
        guard asksWho else { return [] }
        return ["Lena", "Jonas", "Oma"].map { SwiftlySwitcherPerson(id: "proof-" + $0, name: $0, under: nil, image: nil, picture: nil, active: false) }
    }

    static func signIn(_ session: MusicSession) async {
        guard !session.isSignedIn, let login = ProcessInfo.processInfo.environment["MUSIC_PROOF_SIGNIN"], !login.isEmpty else { return }
        let parts = login.split(separator: "|", omittingEmptySubsequences: false).map(String.init)
        guard parts.count == 3 else { return }
        session.signIn.submitAddress(parts[0])
        await wait { session.signIn.view.step == .credentials }
        session.signIn.submitCredentials(name: parts[1], password: parts[2])
    }

    static func run(_ session: MusicSession, _ hands: Hands) async {
        await wait { session.isSignedIn && !session.start.rails.rails.isEmpty }
        if HolenProof.scene != nil {
            HolenProof.install()
            if let page = HolenProof.route { hands.push(page); return }
        }
        let tiles = session.start.rails.rails.flatMap(\.tiles)
        let skip = max(defaults.integer(forKey: "MusicProofPick"), 0)
        if word("Play") != nil, let album = tiles.map(\.target).filter({ $0.albumId != nil }).dropFirst(skip).first {
            MusicTVPlay.shared.play(album, push: hands.push)
            try? await Task.sleep(for: .seconds(4))
        }
        if word("Player") != nil { hands.player(); return }
        if word("Settings") != nil { hands.profile(); return }
        if let tab = word("Tab") {
            hands.place(tab == "search" ? .search : .library)
            let library = session.libraryModel()
            switch word("Capsule") {
            case "playlists": library.toggle(.playlists)
            case "artists": library.toggle(.artists)
            case "songs": library.toggle(.songs)
            case "albums": library.toggle(.albums)
            default: break
            }
        }
        guard let which = word("Route") else { return }
        func first(_ fits: (MusicRoute) -> Bool) -> MusicRoute? { tiles.compactMap(\.route).filter(fits).dropFirst(skip).first }
        var route: MusicRoute?
        switch which {
        case "album": route = first { if case .album = $0 { true } else { false } }
        case "genre": route = first { if case .genre = $0 { true } else { false } }
        case "mix": route = first { if case .mix = $0 { true } else { false } }
        case "favourites": route = .favourites
        case "rail": route = .rail(.added)
        case "artist", "playlist":
            // The library's list has them on every server; Start does not.
            let library = session.libraryModel()
            library.toggle(which == "artist" ? .artists : .playlists)
            hands.place(.library)
            func rows() -> [EntityRow] {
                guard case .loaded(let rows, _, _) = library.view.screen else { return [] }
                return rows.filter { $0.kind == (which == "artist" ? .artist : .playlist) }
            }
            await wait { rows().count > skip }
            route = rows().dropFirst(skip).first?.route
        default: break
        }
        if let route { hands.push(route) } else { print("[music-ui] proof: no \(which) found") }
    }
}
#endif
