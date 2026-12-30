import Foundation

/// The loop that tells a page which song the player plays (`setPlaying(trackId)` on every change of the track),
/// so the row of that song carries the marker. Sends the current id first. Returns when the Task is cancelled.
@MainActor
func followPlaying(player: PlayerVm?, send: @escaping @Sendable (String?) -> Void) async {
    guard let player else { return }
    let nowBit = partPlayerNow()
    var seen = player.version()
    var last = player.playingTrackId()
    await Task.detached(priority: .userInitiated) { [last] in send(last) }.value
    // The page marks its rows inside `send`, a long list on the main actor would cost frames.
    while !Task.isCancelled {
        guard let change = try? await player.changed(seen: seen) else { return }
        seen = change.version
        guard change.parts & nowBit != 0 else { continue }
        let id = player.playingTrackId()
        if id != last {
            last = id
            await Task.detached(priority: .userInitiated) { send(id) }.value
        }
    }
}
