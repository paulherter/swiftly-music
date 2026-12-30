import Foundation
import Observation

/// **The Hörbücher page on the core's browse tree** (`AutoBrowseVm`: `lib:audiobooks` lists the books, `audiobook:<id>`
/// lists the parts of one). The core has no audiobook view model of its own yet; this adapter is the one seam the page
/// reads through, so a dedicated `AudiobooksVm` (with the resume place per book) replaces it without a screen change.
/// Limits are set so large that no paging rows appear.
@MainActor
@Observable
public final class AudiobooksModel {
    /// The list of one node as it shows now (`nil` until the first answer).
    public private(set) var lists: [String: AutoListView] = [:]
    /// Whether the server has audiobooks at all (`lib:audiobooks` is in the library list): the entry only shows then.
    public private(set) var hasBooks = false

    @ObservationIgnored private let vm: AutoBrowseVm
    @ObservationIgnored private let seen: UInt64
    @ObservationIgnored private var watched: Set<String> = ["tab:library", AudiobooksModel.booksNode]
    @ObservationIgnored private var player: PlayerModel?

    nonisolated public static let booksNode = "lib:audiobooks"
    nonisolated public static func bookNode(_ id: String) -> String { "audiobook:\(id)" }

    public init(vm: AutoBrowseVm) {
        self.vm = vm
        seen = vm.version()
        vm.send(intent: .setLimits(limits: AutoLimits(maxTabs: 4, maxItems: 5000, artworkPx: 600)))
    }

    public func setOnline(_ online: Bool) {
        vm.send(intent: .setOnline(online: online))
        // The core clears its lists on a network change and nobody else asks again: re-open what is watched.
        if online { reopenWatched() }
    }

    /// Another account became the active one: the core forgets the old account's lists, the books of the old one go,
    /// and the lists the base pages need are asked again.
    public func reset() {
        vm.send(intent: .reset)
        lists = [:]
        hasBooks = false
        watched = ["tab:library", Self.booksNode]
        reopenWatched()
    }

    private func reopenWatched() {
        for node in watched { vm.send(intent: .open(node: node)) }
        read()
    }

    /// Opens the library list once to learn whether the server has books; the entry in Bibliothek reads `hasBooks`.
    public func probe() {
        vm.send(intent: .open(node: "tab:library"))
        read()
    }

    /// Asks for a node (the book list, or the parts of one book).
    public func open(_ node: String) {
        watched.insert(node)
        vm.send(intent: .open(node: node))
        read()
    }

    public func retry(_ node: String) {
        vm.send(intent: .retry(node: node))
        read()
    }

    /// Plays a node: a book (from its place, as the core resolves it) or one part of it.
    public func play(_ node: String) { vm.send(intent: .play(node: node)) }

    /// The nodes of a ready list, without paging and shuffle rows.
    public func books(of node: String) -> [AutoNode] {
        guard case .ready(let nodes, _, _)? = lists[node]?.state else { return [] }
        return nodes.filter { $0.kind == .folder || $0.kind == .song }
    }

    /// Returns when the calling Task is cancelled.
    public func observe() async {
        read()
        await observeChanges(from: seen, changed: { [vm] seen in try await vm.changed(seen: seen) }) { _ in read() }
    }

    private func read() {
        for node in watched {
            let view = vm.list(node: node)
            if lists[node] != view { lists[node] = view }
        }
        let library = lists["tab:library"]
        if case .ready(let nodes, _, _)? = library?.state {
            let has = nodes.contains { $0.id == Self.booksNode }
            if has != hasBooks { hasBooks = has }
        }
    }
}
