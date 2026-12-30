import SwiftlyDesign
import SwiftUI

/// **Where the big player comes from and goes to**: the shared cover both apps use (`swiftlyPlayerCover`), out of Music's mini
/// player. Sits on the root's places; the mini player carries `MusicPlayerCover.source`.
struct MusicPlayerCover: ViewModifier {
    static let source = "music-player"

    let sheet: SheetState
    let now: NowPlayingSource?
    let geo: SheetGeometry
    let namespace: Namespace.ID
    /// The playback keys: the root's own do not reach through a cover.
    let keys: AnyView
    @Environment(\.musicPush) private var push

    func body(content: Content) -> some View {
        content
            .swiftlyPlayerCover(item: Binding(get: { sheet.cover }, set: { sheet.cover = $0 }), source: Self.source, in: namespace,
                                reduceMotion: Theme.motionReduced, fades: true,
                                mayClose: { mayClose(at: $0) }, stands: { sheet.send(.stands($0)) }, onDismiss: { sheet.send(.gone) }) { _ in
                PlayerStage(sheet: sheet, now: now, geo: geo)
                    .background { keys }
                    .environment(\.musicPush, push)
                    .dynamicTypeSize(...DynamicTypeSize.accessibility1)
                    .preferredColorScheme(.dark)
                    .swiftlyFullRateOnTouch()
            }
            // Its first build, unseen and while nothing moves.
            .background {
                if sheet.ready, let now {
                    NowPlayingSheet(sheet: sheet, now: now, geo: geo)
                        .opacity(0)
                        .allowsHitTesting(false)
                        .accessibilityHidden(true)
                }
            }
            .task(id: now == nil) { if now != nil { await sheet.warmContent() } }
            #if DEBUG
            .task {
                guard UserDefaults.standard.string(forKey: "MusicProofSheet") != nil else { return }
                try? await Task.sleep(for: .seconds(UserDefaults.standard.object(forKey: "MusicProofSheetAfter") == nil ? 10 : UserDefaults.standard.double(forKey: "MusicProofSheetAfter")))
                sheet.send(.open)
            }
            #endif
    }

    /// The player's own word when the system is about to pull it down. A list under the finger that is not at its top has the
    /// system's: it scrolls back first.
    private func mayClose(at finger: CGPoint) -> Bool {
        // One of the sheets over the player takes its own pull; the time bar holds the finger; full-screen lyrics shrink first.
        if sheet.menu != nil || MusicMenuState.shared.request != nil || AppCore.shared.deviceSheet.isOpen || ActionSheetState.shared.opened { return false }
        if sheet.showsFullLyrics(landscape: geo.landscape) || now?.scrubbing == true { return false }
        // A row's handle lifts the row.
        let handles = geo.column.maxX - QueueMetric.handle
        return !(sheet.pane == .queue && finger.x > handles && finger.y > geo.headCover.maxY + QueueMetric.barTop + QueueMetric.barHeight
                 && finger.y < geo.full.minY + geo.rows.seekTop)
    }
}

/// What stands in the cover. The song it showed last stays while the cover leaves because the music is over.
private struct PlayerStage: View {
    let sheet: SheetState
    let now: NowPlayingSource?
    let geo: SheetGeometry
    @State private var last: NowPlayingSource?

    var body: some View {
        ZStack {
            Theme.reason
            if let shown = now ?? last { NowPlayingSheet(sheet: sheet, now: shown, geo: geo) }
        }
        #if DEBUG
        .background { if PlayerWayProbe.on { PlayerWayProbe() } }
        #endif
        .ignoresSafeArea()
        .onChange(of: now.map(ObjectIdentifier.init), initial: true) { if let now { last = now } }
    }
}
