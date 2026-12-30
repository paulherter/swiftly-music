import SwiftlyMusicCore

/// **Songs taken out of a playlist one after another, and one way back for all of them**: while the note with "Rückgängig" stands,
/// each further removal joins it; once it has gone, the next removal begins anew.
@MainActor
final class SongRemovals {
    struct Song: Equatable {
        /// The row it stood on when it was removed.
        let index: Int
        let id: String
        let title: String
    }

    /// The core remembers this many removed songs (`REMOVED_KEPT`).
    static let most = 200

    private(set) var songs: [Song] = []
    /// The note that offers the way back.
    private var note: UInt64?

    /// After the song has left the list: says so, together with those the standing note already names.
    func removed(_ song: Song, tell edit: PlaylistEditModel, restore: @escaping @MainActor (Song) -> Void) {
        if edit.toast == nil || edit.toast?.id != note { songs = [] }
        songs = Array((songs + [song]).suffix(Self.most))
        let text = songs.count == 1 ? String(localized: "„\(song.title)“ entfernt") : String(localized: "\(songs.count) Songs entfernt")
        edit.show(text, actionLabel: String(localized: "Rückgängig")) { [self] in
            // The last one first: every index counts from the list its song left.
            let back = songs.reversed()
            songs = []
            back.forEach(restore)
        }
        note = edit.toast?.id
    }
}
