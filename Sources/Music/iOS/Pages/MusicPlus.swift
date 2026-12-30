import SwiftlyDesign
import SwiftlyMusicCore
import SwiftUI

/// **The plus beside a song**: a tap puts it into Lieblingssongs and the plus becomes a tick in the accent. A tap on the tick
/// opens "Zu Playlist hinzufügen", where Lieblingssongs stands first and takes the song out again.
@MainActor
@Observable
final class MusicPlusPick {
    static let shared = MusicPlusPick()
    /// Takes the song out of Lieblingssongs; `nil` while the list was not opened by a tick.
    private(set) var remove: (@MainActor () -> Void)?

    static func tap(on: Bool, toggle: @escaping @MainActor () -> Void, add: @MainActor () -> Void) {
        guard on else { toggle(); return }
        shared.remove = toggle
        add()
    }

    /// The list is gone.
    func over() { if remove != nil { remove = nil } }
}

struct MusicPlusButton: View {
    let id: String
    let on: Bool
    var glyph: CGFloat = 22   // token-lint: allow template: plus beside a title
    var side = SwiftlyTokens.Size.controlHeight
    var ink = PlayerInk.white
    /// In the players: the tick stands in a disc, alone beside a title the bare tick looked lost.
    var disc = false
    /// Another list than the song's own, or a row that knows no id.
    var add: (@MainActor () -> Void)?
    let toggle: @MainActor () -> Void

    private static let inDisc: CGFloat = 0.6   // token-lint: allow tick inside its disc
    private static let small: CGFloat = 0.8   // token-lint: allow template motion: the tick comes from 0.8

    var body: some View {
        Button { MusicPlusPick.tap(on: on, toggle: toggle) {
            if let add { add() } else if !id.isEmpty { AppCore.shared.session.playlistEditModel().openAdd(.songs(ids: [id])) }
        } } label: {
            ZStack {
                image("plus", ink).opacity(on ? 0 : 1).scaleEffect(on && !Theme.motionReduced ? Self.small : 1)
                tick.opacity(on ? 1 : 0).scaleEffect(on || Theme.motionReduced ? 1 : Self.small)
            }
            .animation(SwiftlyMotion.animation(.toggle, reduceMotion: Theme.motionReduced), value: on)
            .frame(width: side, height: side)
            .contentShape(Rectangle())
        }
        .buttonStyle(Theme.PressButton())
        .accessibilityLabel(on ? Text("Zu Playlist hinzufügen") : Text("Zu Lieblingssongs hinzufügen"))
        .accessibilityValue(on ? Text("In Lieblingssongs") : Text(verbatim: ""))
    }

    @ViewBuilder private var tick: some View {
        if disc {
            Image(icon: "checkmark", size: glyph * Self.inDisc)
                .font(.app(size: glyph * Self.inDisc, weight: .bold))
                .foregroundStyle(SwiftlyTokens.Colors.textOnAccent.color)
                .frame(width: glyph + 2, height: glyph + 2)   // token-lint: allow disc as large as the plus
                .background(Theme.accent, in: Circle())
        } else {
            image("checkmark", Theme.accent)
        }
    }

    private func image(_ name: String, _ color: Color) -> some View {
        Image(icon: name, size: glyph).font(.app(size: glyph)).foregroundStyle(color)
    }
}
