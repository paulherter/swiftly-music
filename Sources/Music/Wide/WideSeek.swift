import SwiftlyDesign
import SwiftUI

/// **The time line of the wide player**, elapsed and remaining time at its two ends. The only wide view that reads the
/// position, so a tick of the clock re-runs this and nothing around it. `live`: off while nobody sees it.
struct WideSeek: View {
    let now: NowPlayingSource
    var live = true
    /// Width of a time's place at each end, and its room to the line.
    let slot: CGFloat
    let gap: CGFloat
    /// The time under the pointer stands over the bar, clear of the buttons above the line.
    private static let lift = WideBarMetric.timeMiddle - WideBarMetric.touch / 2
    /// The song that was playing when the line was taken.
    @State private var grabbed: String?

    var body: some View {
        let position = live ? now.position : 0
        // A length nobody told yet: an empty line that takes no touch, and no time left.
        let known = live && now.duration > 0
        let duration = known ? now.duration : 1
        HStack(spacing: gap) {
            time(PlayerClock.text(position), alignment: .leading)
            SwiftlyPlayerScrubber(position: known ? Binding(get: { now.position }, set: { now.position = $0 }) : .constant(0),
                                  duration: duration, notches: [], hitTop: 0, hoverInk: Theme.accent, previewLift: Self.lift, label: Text("Abspielstelle"),
                                  spokenValue: String(localized: "\(TimeSlider.spoken(position)) von \(TimeSlider.spoken(duration))"),
                                  pieces: { _ in [SwiftlyPlayerPiece(from: 0, until: 1)] }, snap: { _, _ in nil },
                                  onActive: held, interaction: WideMetric.desktop ? .pointer : .touch, device: .phone,
                                  previewFor: { SwiftlyPlayerPreview(image: nil, chapterName: "", time: PlayerClock.text($0)) })
                .allowsHitTesting(known)
            time("−" + PlayerClock.text(max(duration - position, 0)), alignment: .trailing)   // a minus sign, not a hyphen
                .opacity(known || !live ? 1 : 0)
        }
        // The line can go away while it is held: its end never arrives, so let go here.
        .onDisappear { if now.scrubbing { now.scrubbing = false } }
    }

    private func time(_ text: String, alignment: Alignment) -> some View {
        Text(verbatim: text)
            .growing(Theme.captionDefaultStep.size, .semibold)
            .monospacedDigit()
            .foregroundStyle(PlayerInk.white)
            .lineLimit(1)
            .fixedSize()
            .frame(minWidth: slot, alignment: alignment)
            .dynamicTypeSize(...DynamicTypeSize.xLarge)
            .accessibilityHidden(true)   // the line already reads position and length
            .allowsHitTesting(false)
    }

    private func held(_ on: Bool) {
        now.scrubbing = on
        if on { grabbed = now.id; return }
        // The next song began under the pointer: the place meant the old one. VoiceOver seeks without a grab.
        if grabbed == nil || grabbed == now.id { now.onSeek(now.position) }
        grabbed = nil
    }
}
