import Foundation
import Observation

/// The `@MainActor @Observable` adapter of `SignInVm`. The whole screen (texts, labels, step, busy,
/// error) is one `SignInView` that comes ready from the core.
@MainActor
@Observable
public final class SignInModel {
    public private(set) var view: SignInView

    @ObservationIgnored private let vm: SignInVm
    @ObservationIgnored private var seen: UInt64

    public init(vm: SignInVm) {
        self.vm = vm
        self.seen = vm.version()
        self.view = vm.view()
    }

    /// Step one: the server address as typed, with the user's own headers for it (almost always none).
    public func submitAddress(_ address: String, headers: [OwnHeader] = []) {
        SignInWait.shared.begin(address)
        vm.send(intent: .submitAddress(address: address, headers: headers))
    }
    /// The answer on the step `.moved`: go on at the other address, or back to the field.
    public func answerMove(_ take: Bool) { vm.send(intent: .answerMove(take: take)) }
    /// Quick Connect: a code to approve on another device; again for a new one after it ran out.
    public func startQuickConnect() { vm.send(intent: .startQuickConnect) }
    /// Back from Quick Connect to name and password.
    public func cancelQuickConnect() { vm.send(intent: .cancelQuickConnect) }
    /// Step two: name and password.
    public func submitCredentials(name: String, password: String) {
        vm.send(intent: .submitCredentials(name: name, password: password))
    }
    /// "Wer hört?": a tap on a public user of the server; a second tap on the same one lets go.
    public func choosePerson(_ id: String) { vm.send(intent: .choosePerson(id: id)) }
    /// Back to the address step.
    public func changeAddress() { vm.send(intent: .changeAddress) }
    /// Starts over (adding another account).
    public func reset() { vm.send(intent: .reset) }

    /// Returns when the calling Task is cancelled.
    public func observe() async {
        let viewBit = partSignInView()
        await observeChanges(from: seen, changed: { [vm] seen in try await vm.changed(seen: seen) }) { change in
            guard change.parts & viewBit != 0 else { return }
            let old = view.step
            view = vm.view()
            if old == .detecting, view.step != .detecting { SignInWait.shared.end() }
        }
    }
}
