import CoreMedia
import Testing

@testable import PcmAudio

@Suite("PCM timeline")
struct PcmTimelineTests {
    /// The blocks of one song and the first block of the next (same format) follow each other with no gap and no overlap.
    @Test func ptsIsContinuousAcrossATrackBoundary() throws {
        var timeline = PcmTimeline()
        let rate: UInt32 = 44_100
        var expectedFrames: Int64 = 0
        // Song one: 10 blocks of 4096 frames and a short last block; song two: 3 more blocks. One timeline for both.
        let blocks = Array(repeating: 4096, count: 10) + [1234] + Array(repeating: 4096, count: 3)
        for frames in blocks {
            let pts = timeline.place(frames: frames, sampleRate: rate)
            #expect(pts == CMTime(value: expectedFrames, timescale: Int32(rate)))
            expectedFrames += Int64(frames)
        }
        #expect(CMTimeCompare(timeline.next, CMTime(value: expectedFrames, timescale: Int32(rate))) == 0)
    }

    /// A format change at the boundary keeps the time: 44.1 kHz then 96 kHz continues at the same second.
    @Test func formatChangeKeepsTheTime() {
        var timeline = PcmTimeline()
        _ = timeline.place(frames: 44_100, sampleRate: 44_100)  // exactly one second
        let pts = timeline.place(frames: 96_000, sampleRate: 96_000)
        #expect(abs(pts.seconds - 1.0) < 1e-9)
        #expect(abs(timeline.next.seconds - 2.0) < 1e-9)
    }

    /// After the output ran dry, the next block starts just after `now`, never in the past.
    @Test func catchUpMovesAStaleEndForward() {
        var timeline = PcmTimeline()
        _ = timeline.place(frames: 4096, sampleRate: 48_000)
        let now = CMTime(seconds: 5, preferredTimescale: 48_000)
        timeline.catchUp(to: now)
        #expect(timeline.next.seconds > 5.0)
        #expect(timeline.ahead(of: now) < 0.05)
        // Nothing moves while the end is still ahead of the clock.
        var ahead = PcmTimeline()
        _ = ahead.place(frames: 48_000, sampleRate: 48_000)
        let before = ahead.next
        ahead.catchUp(to: CMTime(seconds: 0.5, preferredTimescale: 48_000))
        #expect(ahead.next == before)
    }

    @Test func resetStartsAtZero() {
        var timeline = PcmTimeline()
        _ = timeline.place(frames: 1000, sampleRate: 44_100)
        timeline.reset()
        #expect(timeline.place(frames: 10, sampleRate: 44_100).seconds == 0)
    }
}

@Suite("PCM sample buffer")
struct PcmSampleBufferTests {
    @Test func buffersCarryFramesFormatAndTime() throws {
        for channels: UInt16 in [1, 2, 6] {
            let format = try PcmSampleBuffer.formatDescription(sampleRate: 48_000, channels: channels)
            let frames = 512
            let samples = [Float](repeating: 0.25, count: frames * Int(channels))
            let pts = CMTime(value: 4096, timescale: 48_000)
            let buffer = try PcmSampleBuffer.make(samples: samples, frames: frames, format: format, pts: pts)
            #expect(CMSampleBufferGetNumSamples(buffer) == frames)
            #expect(CMSampleBufferGetPresentationTimeStamp(buffer) == pts)
            #expect(CMSampleBufferGetDuration(buffer) == CMTime(value: Int64(frames), timescale: 48_000))
            let described = CMSampleBufferGetFormatDescription(buffer)
            let asbd = described.flatMap { CMAudioFormatDescriptionGetStreamBasicDescription($0)?.pointee }
            #expect(asbd?.mSampleRate == 48_000)
            #expect(asbd?.mChannelsPerFrame == UInt32(channels))
        }
    }

    @Test func emptyBlocksAreRejected() throws {
        let format = try PcmSampleBuffer.formatDescription(sampleRate: 44_100, channels: 2)
        #expect(throws: PcmSampleBuffer.Failure.self) {
            _ = try PcmSampleBuffer.make(samples: [], frames: 0, format: format, pts: .zero)
        }
    }
}
