import SwiftlyDesign
import SwiftlyMusicCore
import SwiftUI

/// **A look into the lyrics**: the line that is sung and the next ones on a soft card; a tap opens the lyrics. A song without a text
/// has no card.
struct LyricsCard: View {
    let now: NowPlayingSource
    let open: () -> Void

    private static let lines = 4               // token-lint: allow template: lines of the card
    private static let size: CGFloat = 17      // token-lint: allow template: line of the card
    private static let fill = 0.07             // token-lint: allow template: surface of the card
    private static let ahead = 0.4             // token-lint: allow template: the lines that come
    private static let gap: CGFloat = 6        // token-lint: allow template: line to line

    var body: some View {
        let part = now.lyrics
        if part.state == .synced || part.state == .plain, !part.lines.isEmpty {
            let first = min(Int(part.current ?? 0), max(part.lines.count - Self.lines, 0))
            let shown = part.lines[first ..< min(first + Self.lines, part.lines.count)]
            Button(action: open) {
                VStack(alignment: .leading, spacing: Self.gap) {
                    HStack(spacing: 0) {
                        Text("Songtext").growing(Theme.captionDefaultStep.size, .semibold).foregroundStyle(PlayerInk.quiet)
                        Spacer(minLength: 0)
                        Image(icon: "chevron.right", size: Theme.chevronSize).font(.app(size: Theme.chevronSize)).foregroundStyle(PlayerInk.quiet)
                    }
                    .padding(.bottom, SwiftlyTokens.Spacing.xs)
                    ForEach(shown.indices, id: \.self) { at in
                        let lit = part.current.map { Int($0) == at } ?? false
                        Text(verbatim: part.lines[at].text.isEmpty ? "♪" : part.lines[at].text)
                            .growing(Self.size, .semibold)
                            .foregroundStyle(PlayerInk.white.opacity(lit || part.state == .plain ? 1 : Self.ahead))
                            .lineLimit(1)
                    }
                }
                .frame(maxWidth: .infinity, alignment: .leading)
                .padding(SwiftlyTokens.Spacing.lg)
                .background(PlayerInk.white.opacity(Self.fill), in: RoundedRectangle(cornerRadius: SwiftlyTokens.Radius.tile, style: .continuous))
                .contentShape(Rectangle())
                .animation(SwiftlyMotion.animation(.standard, reduceMotion: Theme.motionReduced), value: part.current)
            }
            .buttonStyle(Theme.PressButton(.wide))
            .accessibilityElement(children: .ignore)
            .accessibilityLabel(Text("Songtext"))
            .accessibilityAddTraits(.isButton)
            .accessibilityAction { open() }
            .dynamicTypeSize(...playerTextCap)
        }
    }
}
