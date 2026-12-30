import Foundation
import Observation

/// The `@MainActor` adapter of `CollectionVm`: play, shuffle and load an album, a playlist or an artist from its tile, without
/// its page. One for the app; the core drops what the user no longer wants (another song started, another account).
@MainActor
public final class CollectionPlayModel {
    /// Why the last one did not work, in the core's words.
    public var onNotice: (String) -> Void = { _ in }
    /// Something was put into the player: the lists that follow what was heard read again.
    public var onPlayed: () -> Void = {}

    private let vm: CollectionVm
    private var loop: Task<Void, Never>?
    /// The downloads asked for here, by the core's key: they must outlive `cancelPlays`.
    private var downloads: [String: CollectionRef] = [:]

    public init(vm: CollectionVm) {
        self.vm = vm
        let seen = vm.version()
        loop = Task { [weak self, vm] in
            await observeChanges(from: seen, changed: { seen in try await vm.changed(seen: seen) }) { _ in self?.look(vm.view()) }
        }
    }

    deinit { loop?.cancel() }

    public func run(_ action: CollectionAction, kind: CollectionKind, id: String) {
        // The core needs only the kind and the id: it reads the rest from the server or the device.
        let reference = CollectionRef(kind: kind, id: id, title: "", image: nil, time: nil, albumKind: nil)
        if action == .download, let key = Self.key(kind, id) { downloads[key] = reference }
        vm.send(intent: .run(reference: reference, action: action))
    }

    /// Drops a play that still waits for the server: something newer was asked for outside this model. The core can only forget
    /// everything that waits, so the downloads among it are asked for again.
    public func cancelPlays() {
        let waiting = vm.view().busy
        guard !waiting.isEmpty else { return }
        vm.send(intent: .cancel)
        for key in waiting { if let reference = downloads[key] { vm.send(intent: .run(reference: reference, action: .download)) } }
    }

    /// The core's key (`album:7`) of what can be downloaded whole.
    private static func key(_ kind: CollectionKind, _ id: String) -> String? {
        switch kind {
        case .album: "album:\(id)"
        case .playlist: "playlist:\(id)"
        default: nil
        }
    }

    private func look(_ view: CollectionView) {
        downloads = downloads.filter { view.busy.contains($0.key) }
        if let notice = view.notice {
            vm.send(intent: .dismissNotice)
            onNotice(notice)
        }
        if let done = view.done, done == .play || done == .shuffle {
            vm.send(intent: .dismissNotice)   // told once
            onPlayed()
        }
    }
}
