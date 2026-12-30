import Foundation

/// The loop of a page whose view may hold thousands of rows: when its part rings, the view is read (copied out of the
/// core) off the main actor, only the finished value lands there. Returns when the calling Task is cancelled.
@MainActor
func followView<View: Sendable>(
    from seen: UInt64,
    part bit: UInt32,
    changed: @escaping @Sendable (UInt64) async throws -> Change,
    read: @escaping @Sendable () -> View,
    apply: @MainActor (View) -> Void
) async {
    var seen = seen
    while !Task.isCancelled {
        guard let change = try? await changed(seen) else { return }
        seen = change.version
        guard change.parts & bit != 0 else { continue }
        let view = await Task.detached(priority: .userInitiated) { read() }.value
        if Task.isCancelled { return }
        apply(view)
    }
}
