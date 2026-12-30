import Foundation

/// The Top Shelf of Swiftly Music on Apple TV: the Player's `Shelf` in Music's own folder, and the address behind each cover.
/// App and extension both hold this file; the extension reads the list and nothing else.
enum MusicShelf {
    /// Must be in the entitlements of **both** targets, as in the Player.
    static let group = "group.de.paulherter.swiftly.music"
    static let shelf = Shelf(folder: FileManager.default.containerURL(forSecurityApplicationGroupIdentifier: group)?
        .appendingPathComponent("Library/Caches", isDirectory: true))

    static let scheme = "swiftlymusic"

    /// What a press on a cover does: Select opens the page, Play starts at once.
    enum Way: String { case open = "oeffnen", play = "abspielen" }

    /// `id` is a `MusicShelfLink` as text, ready for an address.
    static func address(_ id: String, _ way: Way) -> URL? { URL(string: "\(scheme)://\(way.rawValue)?\(id)") }
}
