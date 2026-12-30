#if DEBUG
import Foundation
import SwiftlyMusicCore

/// **SCRIPTED FAKE (DEBUG only).** `-MusicProofHolen <scene>` shows the Holen screens without a Swiftly Engine (the proof
/// account is on another server, where nothing of this shows). It replaces the requests part with made-up items in every
/// state and adds made-up outside hits and missing releases to the real pages. Nothing here exists in a Release build and
/// no request is ever sent.
@MainActor
enum HolenProof {
    static var scene: String? { UserDefaults.standard.string(forKey: "MusicProofHolen") }

    #if os(iOS) || os(tvOS)
    /// The page a scene opens.
    static var route: MusicRoute? {
        switch scene {
        case "album": .outsideAlbum(key: "album:proof-\(max(UserDefaults.standard.integer(forKey: "MusicProofHolenKey"), 1))")
        case "artist": .outsideArtist(key: "artist:proof-1")
        case "fetching": .fetching
        case "approvals": .approvals
        default: nil
        }
    }
    #endif

    private struct Fake {
        let item: OutsideItem
        let status: RequestStatus
        let label: String
        var detail: String?
        var canRequest = false
        var state: RequestItemState {
            RequestItemState(key: item.key, status: status, label: label, detail: detail, canRequest: canRequest)
        }
    }

    private static func item(_ n: Int, _ title: String, _ kind: OutsideKind = .single) -> OutsideItem {
        OutsideItem(key: "album:proof-\(n)", kind: kind, title: WorstCase.text(title, n), line: "\(kind == .album ? "Album" : "Single") · 2026", year: 2026, imageUrl: nil, inLibrary: false)
    }

    private static let items: [Fake] = [
        Fake(item: item(1, "you seem pretty sad for a girl so in love", .album), status: .idle, label: "Anfragen", canRequest: true),
        Fake(item: item(2, "take me home (4 christmas)"), status: .processing, label: "Wird geladen"),
        Fake(item: item(3, "expectations"), status: .pending, label: "Wartet auf Freigabe"),
        Fake(item: item(4, "serena joy"), status: .idle, label: "Anfragen", canRequest: true),
        Fake(item: item(5, "the cure"), status: .available, label: "In deiner Bibliothek"),
        Fake(item: item(6, "drop dead"), status: .failed(reason: nil), label: "Fehlgeschlagen", canRequest: true),
        Fake(item: item(7, "limit"), status: .quotaReached, label: "Limit erreicht", detail: "Dein Limit ist aufgebraucht."),
    ]

    static var outside: [OutsideItem] { items.prefix(3).map(\.item) }

    static var missing: [MissingRelease] {
        items.map { MissingRelease(key: $0.item.key, title: $0.item.title, year: 2026, kind: $0.item.kind == .album ? .album : .single, imageUrl: nil, artist: "", imageAuth: nil, phase: .idle) }
    }

    static func install() {
        let asked = items.filter { $0.status != .idle }
        let rows = asked.enumerated().map { n, fake in
            RequestRow(id: "proof-\(n)", key: fake.item.key, kind: fake.item.kind, title: fake.item.title, line: WorstCase.text("Olivia Rodrigo"), imageUrl: nil,
                       status: fake.status, label: fake.label, detail: fake.detail, createdAt: nil, canWithdraw: fake.status == .pending,
                       canDecide: false, canRetry: fake.canRequest, busy: false)
        }
        let tracks = [("drop dead", "3:44"), ("stupid song", "3:29"), ("serena joy", "2:58"), ("the cure", "3:12")].enumerated().map {
            OutsideTrack(key: "track:proof-\($0.offset)", disc: 1, index: UInt32($0.offset + 1), title: WorstCase.text($0.element.0, $0.offset), duration: $0.element.1, inLibrary: false)
        }
        // One page per item, so every state of the button can be looked at (`-MusicProofHolenKey 3`).
        let albums = items.map { fake in
            OutsideAlbumPage(key: fake.item.key, screen: .loaded(album: OutsideAlbum(
                key: fake.item.key, title: fake.item.title, artist: WorstCase.text("Olivia Rodrigo"), artistKey: "artist:proof-1",
                kindLabel: fake.item.kind == .album ? "Album" : "Single", year: 2026, imageUrl: nil, tracks: tracks, inLibrary: false, libraryId: nil)))
        }
        let artist = OutsideArtist(key: "artist:proof-1", name: WorstCase.text("Olivia Rodrigo"), line: nil, imageUrl: nil,
                                   sections: [OutsideSection(title: "Alben", items: items.prefix(3).map(\.item)),
                                              OutsideSection(title: "Singles und EPs", items: items.dropFirst(3).map(\.item))], libraryId: nil)
        let waiting = rows.prefix(3).map { row in
            RequestRow(id: "wait-" + row.id, key: row.key, kind: row.kind, title: row.title, line: row.line, imageUrl: nil, status: .pending,
                       label: "Wartet auf Freigabe", detail: nil, createdAt: nil, canWithdraw: false, canDecide: true, canRetry: false, busy: false)
        }
        AppCore.shared.session.requests.debugScript(RequestsPart(
            availability: .on(manage: true, autoApprove: false, quota: nil, quotaDays: 0), imageAuth: nil, imageBase: nil, search: .idle,
            artists: [OutsideArtistPage(key: artist.key, screen: .loaded(artist: artist))], albums: albums,
            states: asked.map(\.state) + [RequestItemState(key: "track:proof-2", status: .processing, label: "Wird geladen", detail: nil, canRequest: false)],
            lists: .loaded(mine: rows, waiting: Array(waiting)), mineTitle: "Meine Anfragen", waitingTitle: "Wartet auf Freigabe", emptyText: "Noch nichts angefragt.",
            requestLabel: "Anfragen", withdrawLabel: "Zurückziehen", approveLabel: "Freigeben", declineLabel: "Ablehnen", arrivals: [], libraryChanges: 0, notice: nil))
    }

    static func patched(_ hits: ResultsView) -> ResultsView {
        guard scene != nil else { return hits }
        var copy = hits
        copy.outside = outside
        copy.outsideTitle = "Nicht in deiner Bibliothek"
        return copy
    }

    static func patched(_ missing: [MissingRelease]) -> [MissingRelease] {
        var list = scene != nil && missing.isEmpty ? Self.missing : missing
        // The proof of a missing release whose cover never comes (the server answers 404): the last one's address breaks.
        if ProcessInfo.processInfo.environment["MUSIC_PROOF_BROKEN_COVER"] == "1", let last = list.indices.last, let url = list[last].imageUrl {
            list[last].imageUrl = url.replacingOccurrences(of: "?", with: "-gone?")
        }
        return list
    }
}
#endif
