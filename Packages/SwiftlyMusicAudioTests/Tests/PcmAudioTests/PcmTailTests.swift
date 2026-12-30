import CoreMedia
import Testing

@testable import PcmAudio

@Suite("PCM tail")
struct PcmTailTests {
    private func time(_ seconds: Double) -> CMTime { CMTime(seconds: seconds, preferredTimescale: 48_000) }

    /// A route change in the middle of a block: the sounding block and everything behind it go in again, in order.
    @Test func whatHasNotPlayedComesBack() {
        var tail = PcmTail<Int>()
        for i in 0..<5 { tail.add(i, end: time(Double(i + 1) * 0.1), now: .zero) }
        #expect(tail.unplayed(at: time(0.25)) == [2, 3, 4])
    }

    /// Played blocks are not kept: an hour of music never piles up.
    @Test func playedBlocksAreForgotten() {
        var tail = PcmTail<Int>()
        for i in 0..<1000 { tail.add(i, end: time(Double(i + 1) * 0.1), now: time(Double(i) * 0.1 - 1)) }
        #expect(tail.unplayed(at: time(98.95)).count == 11)
        #expect(tail.unplayed(at: time(200)).isEmpty)
    }

    /// A clock without a time (after the audio service was reset) drops nothing.
    @Test func anInvalidClockKeepsEverything() {
        var tail = PcmTail<Int>()
        tail.add(1, end: time(1), now: .invalid)
        #expect(tail.unplayed(at: .invalid) == [1])
        tail.reset()
        #expect(tail.isEmpty)
    }
}
