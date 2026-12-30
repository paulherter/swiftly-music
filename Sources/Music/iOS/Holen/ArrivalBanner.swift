import SwiftUI
import SwiftlyDesign
import SwiftlyMusicCore
import UIKit

/// **The short "ist da" hint** (the Player's notice card): a wish arrived in the library.
/// It floats over the mini player for 4 s, for an album with "Anzeigen"; a tap on the cross or the time running out closes
/// it (the core remembers it was seen). With VoiceOver it stays until it is closed. Nothing here without an Engine that takes requests.
struct ArrivalBanner: View {
    private let requests = AppCore.shared.session.requests
    /// Opens a page on the shown place.
    let push: @MainActor @Sendable (MusicRoute) -> Void

    var body: some View {
        let arrival = requests.isOn ? requests.part.arrivals.first : nil
        // Not a Group: an animation on a Group leaves together with its only child, and the banner was gone in one frame.
        ZStack(alignment: .top) {
            if let arrival {
                let page = HolenRoute.route(for: arrival.key)
                SwiftlyNotice(card: String(localized: "„\(arrival.title)“ ist da"), caption: "Deine Anfrage",
                              picture: { OutsideCover(url: arrival.imageUrl ?? requests.imageUrl(of: arrival.key), side: 60) },   // token-lint: allow fills the notice's picture
                              actionTitle: page == nil ? "Schließen" : "Anzeigen",
                              action: { requests.dismissArrival(arrival.key); if let page { push(page) } },
                              closeGlyph: Image(icon: "xmark", size: 12), closeLabel: "Schließen") {   // token-lint: allow close glyph, as the Player's notice
                    requests.dismissArrival(arrival.key)
                }
                .musicParts()
                .padding(.horizontal, Theme.edgeSpacing)
                .transition(Motion.notice)
                .spokenNotice(String(localized: "„\(arrival.title)“ ist da"))
                .task(id: arrival.key) {
                    try? await Task.sleep(for: .seconds(4))
                    // Four seconds are too short to reach the card's buttons with VoiceOver.
                    if !Task.isCancelled, !UIAccessibility.isVoiceOverRunning { requests.dismissArrival(arrival.key) }
                }
            }
        }
        .animation(Motion.noticeEase, value: arrival?.key)
    }
}
