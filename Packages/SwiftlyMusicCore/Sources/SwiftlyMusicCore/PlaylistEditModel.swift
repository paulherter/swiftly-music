import Foundation
import Observation
#if canImport(UIKit)
import UIKit
#elseif canImport(AppKit)
import AppKit
#endif

/// The `@MainActor @Observable` adapter of `PlaylistEditVm`: the "Zur Playlist hinzufügen" sheet, "Neue Playlist" and
/// the rename / delete of a library row. The core words every text and decides the screen; the host draws it
/// (`PlaylistEditHost`). `toast` is the short note after a change or a swipe-remove, with an optional action.
@MainActor
@Observable
public final class PlaylistEditModel {
    public struct Toast: Equatable, Sendable {
        public let id: UInt64
        public let message: String
        /// The label of the button ("Rückgängig"), nil for a plain note.
        public let actionLabel: String?
    }

    /// A name question (new playlist, rename): the host draws it as a text alert.
    public struct Prompt: Identifiable {
        public let id = UUID()
        public let title: String
        public let button: String
        public let initial: String
        public let submit: @MainActor (String) -> Void
        public let cancel: @MainActor () -> Void
    }

    /// An "are you sure": one choice with its words. `run` is what the confirming row does.
    public struct Confirmation: Identifiable {
        public let id = UUID()
        public let title: String
        public let message: String
        public let actionLabel: String
        public let run: @MainActor () -> Void
        public let cancel: @MainActor () -> Void
    }

    public private(set) var view: PlaylistEditView
    public var prompt: Prompt?
    public var confirmation: Confirmation?
    public private(set) var toast: Toast?

    @ObservationIgnored private let vm: PlaylistEditVm
    @ObservationIgnored private var seen: UInt64
    @ObservationIgnored private var toastAction: (@MainActor () -> Void)?
    @ObservationIgnored private var toastRun: UInt64 = 0

    public init(vm: PlaylistEditVm) {
        self.vm = vm
        self.seen = vm.version()
        self.view = vm.view()
    }

    // MARK: Intents

    public func openAdd(_ subject: AddSubject) { vm.send(intent: .openAdd(subject: subject)) }
    public func create(name: String) { vm.send(intent: .create(name: name)) }
    public func addTo(_ playlistId: String) { vm.send(intent: .addTo(playlistId: playlistId)) }
    public func addAnyway(_ playlistId: String) { vm.send(intent: .addAnyway(playlistId: playlistId)) }
    public func rename(_ playlistId: String, name: String) { vm.send(intent: .rename(playlistId: playlistId, name: name)) }
    public func askDelete(_ playlistId: String, name: String) { vm.send(intent: .askDelete(playlistId: playlistId, name: name)) }
    public func confirmDelete() { vm.send(intent: .confirmDelete) }
    public func close() { vm.send(intent: .close) }
    public func setOnline(_ online: Bool) { vm.send(intent: .setOnline(online: online)) }

    /// Asks for a name; `submit` gets the trimmed text (never empty).
    public func ask(title: String, button: String, initial: String = "", submit: @escaping @MainActor (String) -> Void,
                    cancel: @escaping @MainActor () -> Void = {}) {
        prompt = Prompt(title: title, button: button, initial: initial, submit: submit, cancel: cancel)
    }

    public func confirm(title: String, message: String, actionLabel: String, run: @escaping @MainActor () -> Void,
                        cancel: @escaping @MainActor () -> Void = {}) {
        confirmation = Confirmation(title: title, message: message, actionLabel: actionLabel, run: run, cancel: cancel)
    }

    // MARK: Toast

    /// Shows a short note; `action` runs when its button is tapped. It goes away by itself after `seconds`.
    public func show(_ message: String, actionLabel: String? = nil, seconds: Double? = nil, action: (@MainActor () -> Void)? = nil) {
        let seconds = seconds ?? Self.time(hasAction: action != nil, spoken: Self.spoken)
        toastRun += 1
        let run = toastRun
        toast = Toast(id: run, message: message, actionLabel: actionLabel)
        toastAction = action
        Task { [weak self] in
            try? await Task.sleep(for: .seconds(seconds))
            self?.dismissToast(run)
        }
    }

    /// Five seconds; with VoiceOver the note is read out first and its button has to be found (as the shared toast).
    public static func time(hasAction: Bool, spoken: Bool) -> Double { hasAction && spoken ? 20 : 5 }

    /// VoiceOver is on.
    public static var spoken: Bool {
        #if canImport(UIKit)
        UIAccessibility.isVoiceOverRunning
        #elseif canImport(AppKit)
        NSWorkspace.shared.isVoiceOverEnabled
        #else
        false
        #endif
    }

    public func runToastAction() {
        let action = toastAction
        dismissToast()
        toastAction = nil   // once, however often the fading button is tapped
        action?()
    }

    /// The note goes. Its button works until the note has faded out: a finger that still saw it is not ignored.
    /// - Parameter id: only while this note stands; the time of an older one must not take a newer one away.
    public func dismissToast(_ id: UInt64? = nil) {
        guard let toast, id == nil || toast.id == id else { return }
        self.toast = nil
        let run = toastRun
        Task { [weak self] in
            try? await Task.sleep(for: Self.fade)
            if let self, self.toastRun == run { self.toastAction = nil }
        }
    }

    /// As long as a note needs to fade out.
    private static let fade: Duration = .milliseconds(400)

    // MARK: Loop

    /// Returns when the calling Task is cancelled.
    public func observe() async {
        let bit = partPageView()
        await observeChanges(from: seen, changed: { [vm] seen in try await vm.changed(seen: seen) }) { change in
            guard change.parts & bit != 0 else { return }
            view = vm.view()
        }
    }
}
