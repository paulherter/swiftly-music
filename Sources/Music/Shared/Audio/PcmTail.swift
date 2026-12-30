import CoreMedia

/// **What the renderer holds but has not played yet.** When the system drops the queued audio (a route change) or the
/// renderer has to be built anew, exactly this part goes in again, so no music is missing. Pure value logic, tested on the
/// Mac with `swift test`.
struct PcmTail<Block> {
    private var blocks: [(block: Block, end: CMTime)] = []

    var isEmpty: Bool { blocks.isEmpty }

    /// Notes a block that went into the renderer; what ended before `now` is forgotten.
    mutating func add(_ block: Block, end: CMTime, now: CMTime) {
        forget(before: now)
        blocks.append((block, end))
    }

    /// The blocks that still sound at or after `now`, in order.
    mutating func unplayed(at now: CMTime) -> [Block] {
        forget(before: now)
        return blocks.map(\.block)
    }

    mutating func reset() { blocks.removeAll() }

    private mutating func forget(before now: CMTime) {
        guard now.isNumeric else { return }
        blocks.removeAll { CMTimeCompare($0.end, now) <= 0 }
    }
}
