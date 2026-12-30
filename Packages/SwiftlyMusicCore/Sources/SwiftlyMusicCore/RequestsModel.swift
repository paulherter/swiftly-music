import Foundation
import Observation

/// The `@MainActor @Observable` adapter of `RequestsVm`: asking a Swiftly Engine for music the library lacks. `part` is
/// everything the screens need: whether it is possible at all, the catalogue search, the open pages outside the library,
/// the status of every item that was asked for, the lists of requests and the arrivals. Without an Engine that takes
/// requests (`isOn == false`) no screen draws any of it.
@MainActor
@Observable
public final class RequestsModel {
    public private(set) var part: RequestsPart

    @ObservationIgnored let vm: RequestsVm
    @ObservationIgnored private var seen: UInt64
    @ObservationIgnored private var wasOn = false
    @ObservationIgnored private var libraryChanges: UInt64 = 0
    /// Asking became possible or went away: Start reads the new releases again.
    @ObservationIgnored public var onAvailability: (@MainActor () -> Void)?
    /// The library gained something: Start and Bibliothek read again.
    @ObservationIgnored public var onLibraryChange: (@MainActor () -> Void)?
    #if DEBUG
    /// DEBUG proof run only (`-MusicProofHolen`): the scripted part replaces the core's.
    @ObservationIgnored public private(set) var scripted = false
    #endif

    public init(vm: RequestsVm) {
        self.vm = vm
        self.seen = vm.version()
        self.part = vm.part()
        self.wanted = UserDefaults.standard.object(forKey: Self.wantedKey) as? Bool ?? true
    }

    /// The switch "Anfragen" of this device; off hides everything about asking. On until it is turned off.
    public var wanted: Bool { didSet { UserDefaults.standard.set(wanted, forKey: Self.wantedKey) } }
    @ObservationIgnored private static let wantedKey = "music.requests.wanted"
    /// The server takes requests from this account.
    public var isPossible: Bool { if case .on = part.availability { true } else { false } }
    /// Whether any part of asking for music may show.
    public var isOn: Bool { wanted && isPossible }

    public func send(_ intent: RequestsIntent) {
        #if DEBUG
        if scripted { return }
        #endif
        vm.send(intent: intent)
    }

    /// The app opened or came back, or the account changed.
    public func check() { send(.check) }
    public func refresh() { send(.refresh) }
    /// A page with statuses or the lists came up (the requests are followed while it is open), or went away.
    public func pageOpened() { send(.pageOpened) }
    public func pageClosed() { send(.pageClosed) }
    public func request(_ key: String) { send(.request(key: key)) }
    public func openAlbum(_ key: String) { send(.openAlbum(key: key)) }
    public func closeAlbum(_ key: String) { send(.closeAlbum(key: key)) }
    public func openArtist(_ key: String) { send(.openArtist(key: key)) }
    public func closeArtist(_ key: String) { send(.closeArtist(key: key)) }
    /// "Try again" on an open page that failed; the page stays counted once.
    public func retryPage(_ key: String) { send(.retryPage(key: key)) }
    /// In the back nothing is followed.
    public func foreground(_ front: Bool) { send(.foreground(front: front)) }
    public func withdraw(id: String) { send(.withdraw(id: id)) }
    public func approve(id: String) { send(.approve(id: id)) }
    public func decline(id: String, reason: String?) { send(.decline(id: id, reason: reason)) }
    public func dismissNotice() { send(.dismissNotice) }
    public func dismissArrival(_ key: String) { send(.dismissArrival(key: key)) }

    /// The status of one item with its words (`nil`: it was not asked for).
    public func item(_ key: String) -> RequestItemState? { part.states.first { $0.key == key } }

    /// Where one item stands (`idle` when it was not asked for).
    public func status(of key: String) -> RequestStatus { item(key)?.status ?? .idle }

    /// The open page of an album outside the library (`loading` until the core answers).
    public func album(_ key: String) -> OutsideAlbumScreen { part.albums.first { $0.key == key }?.screen ?? .loading }

    /// The cover of something on the account's list of requests.
    public func imageUrl(of key: String) -> String? {
        guard case .loaded(let mine, _) = part.lists else { return nil }
        return mine.first { $0.key == key }?.imageUrl
    }

    /// The `Authorization` value for a picture, only for addresses on the Engine it belongs to.
    public func imageAuth(for url: String) -> String? {
        guard let base = part.imageBase, url.hasPrefix(base) else { return nil }
        return part.imageAuth
    }

    /// Returns when the calling Task is cancelled.
    public func observe() async {
        let bit = partRequestsView()
        await observeChanges(from: seen, changed: { [vm] seen in try await vm.changed(seen: seen) }) { change in
            #if DEBUG
            if scripted { return }
            #endif
            guard change.parts & bit != 0 else { return }
            apply(vm.part())
        }
    }

    private func apply(_ new: RequestsPart) {
        part = new
        if isPossible != wasOn {
            wasOn = isPossible
            onAvailability?()
        }
        // The count starts again with another account; only a higher one is news.
        if new.libraryChanges > libraryChanges { onLibraryChange?() }
        libraryChanges = new.libraryChanges
    }

    #if DEBUG
    /// Proof run only: shows this part instead of the core's (a SCRIPTED FAKE; no real server is asked).
    public func debugScript(_ new: RequestsPart) {
        scripted = true
        part = new
    }
    #endif
}
