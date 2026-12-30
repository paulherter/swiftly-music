import Foundation
import Observation

/// The `@MainActor @Observable` adapter of `DeviceApprovalVm`: Quick Connect the other way round. This account approves another
/// device by the code that device shows. The core words every text; the code is never logged.
@MainActor
@Observable
public final class DeviceApprovalModel {
    public private(set) var view: DeviceApprovalView

    @ObservationIgnored private let vm: DeviceApprovalVm
    @ObservationIgnored private let seen: UInt64

    public init(vm: DeviceApprovalVm) {
        self.vm = vm
        self.seen = vm.version()
        self.view = vm.view()
    }

    /// Asks the server whether it offers Quick Connect: when the page appears and after a switch of account.
    public func load() { vm.send(intent: .load) }
    public func submit(code: String) { vm.send(intent: .submit(code: code)) }

    /// Returns when the calling Task is cancelled.
    public func observe() async {
        await observeChanges(from: seen, changed: { [vm] seen in try await vm.changed(seen: seen) }) { _ in
            view = vm.view()
        }
    }
}
