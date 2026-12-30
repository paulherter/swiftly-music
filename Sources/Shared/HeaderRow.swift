import Foundation
import JellyfinKit

/// A row in "Advanced": name and value of a custom header.
///
/// **Its own identity, not the index.** Whoever removes the second of three rows
/// should not watch the third's value slide into the second while still typing.
struct HeaderRow: Identifiable, Equatable {
    let id = UUID()
    var name = ""
    var value = ""

    /// Swiftly sets this one itself: the row says so instead of silently doing nothing.
    var locked: Bool { OwnHeaders.isLocked(name) }

    static func from(_ headers: [OwnHeader]) -> [HeaderRow] {
        headers.map { HeaderRow(name: $0.name, value: $0.value) }
    }
}

extension Array where Element == HeaderRow {
    /// What of this may go out, through the same gate as everywhere.
    var headers: [OwnHeader] {
        OwnHeaders.cleaned(map { OwnHeader(name: $0.name, value: $0.value) })
    }
}
