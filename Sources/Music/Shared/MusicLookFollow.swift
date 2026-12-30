import Foundation
import Security
import SwiftlyMusicCore

/// **The support, the gifts and the look of Swiftly Player on the same device.** The Player leaves a short text in the
/// keychain group both apps may read; Music reads it at launch and on every return, and never writes or deletes it. The rules
/// (how long it counts, what is taken over) are the core's: `LookModel.followPlayer`.
@MainActor
enum MusicLookFollow {
    private static let service = "de.paulherter.swiftly.passedon"
    private static let account = "support"

    /// Reads the note and hands it to the looks. The app icon follows when the worn look changed.
    static func now() {
        // Bought in Music itself: the Player's "no support" must not switch it off.
        if SupportModel.shared.status.isSupporter { return LookStore.shared.endSeasonIfOver() }
        let before = LookStore.shared.saved
        LookStore.shared.follow(note: note())
        LookStore.shared.endSeasonIfOver()
        if LookStore.shared.saved != before { Task { await LookIcon.restore() } }
    }

    private static func note() -> String? {
        #if DEBUG
        // `-MusicProofNote '<json>'`: a note of its own for proof runs, stored and read the same way under the proof service.
        let arguments = ProcessInfo.processInfo.arguments   // not `UserDefaults`, which would read the braces as a list
        if let index = arguments.firstIndex(of: "-MusicProofNote"), index + 1 < arguments.count {
            let made = arguments[index + 1]
            var item = query(service + ".proof")
            SecItemDelete(item as CFDictionary)
            item[kSecValueData as String] = Data(made.utf8)
            item[kSecAttrAccessible as String] = kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly
            let status = made.isEmpty ? errSecSuccess : SecItemAdd(item as CFDictionary, nil)
            print("[music-looks] proof note written: \(status)")
            // An unsigned simulator build has no keychain group to write to: the note is taken as it is.
            return status == errSecMissingEntitlement ? made : read(service + ".proof")
        }
        #endif
        return read(service)
    }

    private static func query(_ service: String) -> [String: Any] {
        [kSecClass as String: kSecClassGenericPassword, kSecAttrService as String: service, kSecAttrAccount as String: account,
         kSecAttrSynchronizable as String: false, kSecUseDataProtectionKeychain as String: true]
    }

    /// Nothing there, no right to it, the device not unlocked yet: all the same `nil`, and the core keeps what it knew.
    private static func read(_ service: String) -> String? {
        var item = query(service)
        item[kSecReturnData as String] = true
        item[kSecMatchLimit as String] = kSecMatchLimitOne
        var found: CFTypeRef?
        guard SecItemCopyMatching(item as CFDictionary, &found) == errSecSuccess, let data = found as? Data else { return nil }
        return String(data: data, encoding: .utf8)
    }
}
