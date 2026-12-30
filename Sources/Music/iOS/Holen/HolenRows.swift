import SwiftlyMusicCore

/// Where a title outside the library goes: the Holen page of an album, whose button opens the library's own page once the
/// album is there. An artist has its own page, a song none. One rule for the tap and for the zoom source, so the page zooms
/// out of the tile it was tapped in.
@MainActor
enum HolenRoute {
    static func route(for key: String) -> MusicRoute? {
        if key.hasPrefix("album:") { return .outsideAlbum(key: key) }
        if key.hasPrefix("artist:") { return .outsideArtist(key: key) }
        return nil
    }
}
