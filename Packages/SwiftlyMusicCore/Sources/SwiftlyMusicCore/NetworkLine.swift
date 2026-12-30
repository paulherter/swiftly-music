import Foundation
import Network

/// **What the way out counts as**: no line, Wi-Fi (or a cable), or mobile data. Downloads "only over Wi-Fi" and the mobile
/// quality hang on it. No type of the core in here, so the host tests read the rule as it is.
enum NetworkLine: Equatable {
    case none, wifi, cellular

    /// Mobile only when the way says so, as in the Player (`CurrentNetwork`): a VPN names a tunnel of its own, and Wi-Fi under it
    /// stays Wi-Fi. A tunnel that names nothing at all counts as mobile where the system calls the way expensive (a VPN over
    /// mobile data), so nobody's data plan pays for the guess.
    static func of(online: Bool, wifi: Bool, wired: Bool, cellular: Bool, expensive: Bool) -> NetworkLine {
        guard online else { return .none }
        if wifi || wired { return .wifi }
        return cellular || expensive ? .cellular : .wifi
    }

    init(_ path: NWPath) {
        self = Self.of(
            online: path.status == .satisfied, wifi: path.usesInterfaceType(.wifi), wired: path.usesInterfaceType(.wiredEthernet),
            cellular: path.usesInterfaceType(.cellular), expensive: path.isExpensive)
    }
}
