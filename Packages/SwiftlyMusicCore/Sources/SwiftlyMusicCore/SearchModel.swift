import Foundation
import Observation

/// The `@MainActor @Observable` adapter of `SearchVm` (Suche). The 300 ms debounce lives in the core: the host
/// sends every keystroke with `setText`. `submit` / `tapRecent` remember a term, so send `submit` when a result opens.
@MainActor
@Observable
public final class SearchModel {
    public private(set) var view: SearchView

    @ObservationIgnored private let vm: SearchVm
    @ObservationIgnored private var seen: UInt64

    public init(vm: SearchVm) {
        self.vm = vm
        self.seen = vm.version()
        self.view = vm.view()
    }

    /// Plugs in the search outside the library (a Swiftly Engine); before the first `load`.
    public func setOutsideSearch(_ requests: RequestsModel) { vm.setOutsideSearch(requests: requests.vm) }
    public func load() { vm.send(intent: .load) }
    /// The first look, off the main thread: the core's `load` restores from its database inside `send` (a hitch when it
    /// ran in the page's first frame). The view is read again on the main actor afterwards.
    public func start() async {
        let vm = vm
        await Task.detached(priority: .userInitiated) { vm.send(intent: .load) }.value
        view = vm.view()
    }
    public func setText(_ text: String) { vm.send(intent: .setText(text: text)) }
    public func submit() { vm.send(intent: .submit) }
    public func tapRecent(_ term: String) { vm.send(intent: .tapRecent(term: term)) }
    public func clearRecents() { vm.send(intent: .clearRecents) }
    public func removeRecent(_ term: String) { vm.send(intent: .removeRecent(term: term)) }
    /// A capsule tap; the first capsule "Alle" has no kind and clears it.
    public func toggle(_ kind: SearchKind?) {
        if let kind { vm.send(intent: .toggleKind(kind: kind)) } else { vm.send(intent: .clearKind) }
    }
    public func retry() { vm.send(intent: .retry) }
    public func setOnline(_ online: Bool) { vm.send(intent: .setOnline(online: online)) }
    public func playSong(id: String) { vm.send(intent: .playSong(id: id)) }
    /// One song hit (its id): Als Nächstes, Zur Warteschlange, Mix zu diesem Song.
    public func songPlayNext(id: String) { vm.send(intent: .songPlayNext(id: id)) }
    public func songAddToQueue(id: String) { vm.send(intent: .songAddToQueue(id: id)) }
    public func songMix(id: String) { vm.send(intent: .songMix(id: id)) }
    /// The heart of one song row (its id); the offline manager re-reads the favourites afterwards.
    @ObservationIgnored public var onFavouritesChanged: (() -> Void)?
    public func toggleFavourite(id: String) { vm.send(intent: .toggleFavourite(id: id)); onFavouritesChanged?() }
    /// "Laden" / "Download entfernen" in one song's menu (its id).
    public func downloadSong(id: String) { vm.send(intent: .downloadSong(id: id)) }
    public func removeSongDownload(id: String) { vm.send(intent: .removeSongDownload(id: id)) }

    /// `view.notice` (a refused heart, a mix that did not come) was read.
    public func dismissNotice() { vm.send(intent: .dismissNotice) }

    /// Returns when the calling Task is cancelled.
    public func observe() async {
        let bit = partPageView()
        await followView(from: seen, part: bit, changed: { [vm] seen in try await vm.changed(seen: seen) }, read: { [vm] in vm.view() }) { view = $0 }
    }
}
