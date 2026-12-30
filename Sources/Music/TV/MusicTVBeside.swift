import SwiftUI
import SwiftlyDesign
import SwiftlyMusicCore

// What stands beside the sleeve of the big player: the lyrics, or what comes next.

// MARK: - Lyrics

/// **The words, large and calm.** Synced lines follow the song by themselves: the lit one rests at two fifths of the height,
/// both ends fade. Lines without times cannot follow: they are all equally bright and the remote walks through them.
struct MusicTVLyrics<Place: Hashable>: View {
    let now: NowPlayingSource
    let resting: Bool
    @FocusState.Binding var focus: Place?
    let line: (Int) -> Place

    private var size: CGFloat { resting ? MusicTVSpec.lyricsSizeRest : MusicTVSpec.lyricsSize }
    private var height: CGFloat { (resting ? MusicTVSpec.lyricsBottomRest : MusicTVSpec.lyricsBottom) - MusicTVSpec.lyricsTop }

    var body: some View {
        let part = now.lyrics
        let synced = part.state == .synced
        ScrollViewReader { proxy in
            ScrollView(.vertical) {
                VStack(alignment: .leading, spacing: (size * 0.32).rounded()) {   // token-lint: allow drawn gap in proportion to the type
                    ForEach(Array(part.lines.enumerated()), id: \.offset) { at, words in
                        if synced {
                            MusicTVLyricLine(text: words.text, size: size, light: light(at, part.current)).equatable().id(at)
                        } else {
                            MusicTVLyricLine(text: words.text, size: size, light: focus == line(at) ? .lit : .plain).equatable()
                                .focusable(!resting && !words.text.isEmpty)
                                .focused($focus, equals: line(at))
                                .id(at)
                        }
                    }
                    if part.source == .lrcLib {
                        Text("Text von LrcLib")
                            .font(MusicTVType.meta)
                            .foregroundStyle(SwiftlyTokens.Colors.textOnGlass.color)
                            .opacity(MusicTVSpec.lyricsSung)
                    }
                }
                .frame(width: MusicTVSpec.lyricsWidth, alignment: .leading)
                // Room so the first and the last line can stand at the lit place too.
                .padding(.top, synced ? height * MusicTVSpec.lyricsAnchor : 0)
                .padding(.bottom, synced ? height * (1 - MusicTVSpec.lyricsAnchor) : height * Self.plainFade)
            }
            .scrollIndicators(.hidden)
            .scrollDisabled(synced)
            .onAppear { if synced { place(part.current, proxy) } }
            .onChange(of: part.current) { _, current in
                guard synced else { return }
                if Theme.motionReduced { place(current, proxy) } else {
                    withAnimation(SwiftlyMotion.animation(.emphasized)) { place(current, proxy) }
                }
            }
            .id(part.trackId)
        }
        .frame(width: MusicTVSpec.lyricsWidth, height: height, alignment: .topLeading)
        .mask { if synced { ends } else { end } }
        .padding(.leading, MusicTVSpec.lyricsLeading)
        .padding(.top, MusicTVSpec.lyricsTop)
    }

    private func place(_ current: UInt32?, _ proxy: ScrollViewProxy) {
        proxy.scrollTo(Int(current ?? 0), anchor: UnitPoint(x: 0, y: MusicTVSpec.lyricsAnchor))
    }

    private func light(_ at: Int, _ current: UInt32?) -> MusicTVLyricLine.Light {
        guard let current else { return .coming }
        return at == Int(current) ? .lit : at < Int(current) ? .sung : .coming
    }

    /// The share at the bottom over which lines without times run out.
    private static var plainFade: CGFloat { 0.3 }

    private var end: some View {
        let black = SwiftlyTokens.Colors.baseBlack.color
        return LinearGradient(stops: [.init(color: black, location: 0), .init(color: black, location: 1 - Self.plainFade),
                                      .init(color: black.opacity(0), location: 1)],
                              startPoint: .top, endPoint: .bottom)
    }

    private var ends: some View {
        let black = SwiftlyTokens.Colors.baseBlack.color
        return LinearGradient(stops: [.init(color: black.opacity(0), location: 0), .init(color: black, location: 0.18),
                                      .init(color: black, location: 0.72), .init(color: black.opacity(0), location: 1)],
                              startPoint: .top, endPoint: .bottom)
    }
}

/// One line. Equal while its words and its light are, so a step of the song redraws two lines, not the page.
private struct MusicTVLyricLine: View, Equatable {
    enum Light: Double {
        case sung, lit, coming, plain

        var opacity: Double {
            switch self {
            case .sung: MusicTVSpec.lyricsSung
            case .lit: 1
            case .coming: MusicTVSpec.lyricsComing
            case .plain: MusicTVSpec.lyricsPlain
            }
        }
    }
    let text: String
    let size: CGFloat
    let light: Light

    var body: some View {
        Group {
            if text.trimmingCharacters(in: .whitespaces).isEmpty {
                Color.clear.frame(height: (size * 0.6).rounded())   // token-lint: allow drawn pause between verses
            } else {
                Text(verbatim: text)
                    .font(MusicTVType.lyrics(size))
                    .fixedSize(horizontal: false, vertical: true)
                    .frame(maxWidth: .infinity, alignment: .leading)
            }
        }
        .foregroundStyle(SwiftlyTokens.Colors.textOnGlass.color)
        .opacity(light.opacity)
        .animation(Theme.motion(SwiftlyMotion.standard), value: light)
    }
}

/// Lyrics on their way: bars where the lines will stand. Nothing to focus.
struct MusicTVLyricsPlaceholder: View {
    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            ForEach(Array(MusicTVSpec.lyricsBars.enumerated()), id: \.offset) { at, share in
                if share > 0 {
                    SwiftlySkeleton(corner: MusicTVSpec.lyricsBarCorner,
                                    fill: SwiftlyTokens.Colors.textOnGlass.color.opacity(MusicTVSpec.lyricsBarFill * (1 - Double(at) * MusicTVSpec.lyricsBarFade)))
                        .frame(width: MusicTVSpec.lyricsWidth * share, height: MusicTVSpec.lyricsBarHeight)
                        .frame(height: MusicTVSpec.lyricsBarPitch, alignment: .top)
                } else {
                    Color.clear.frame(height: MusicTVSpec.lyricsBarPause)
                }
            }
        }
        .frame(width: MusicTVSpec.lyricsWidth, alignment: .topLeading)
        .padding(.leading, MusicTVSpec.lyricsLeading)
        .padding(.top, MusicTVSpec.lyricsBarTop)
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(Text("Lädt"))
    }
}

/// One line in the middle of the player's right half, where there is nothing else to show.
struct MusicTVBesideLine: View {
    let text: Text
    let top: CGFloat
    /// Why, in quiet words under it.
    var line: Text?

    var body: some View {
        VStack(spacing: SwiftlyTokens.TV.Spacing.xs) {
            text.font(MusicTVType.notice)
            if let line { line.font(MusicTVType.meta).opacity(MusicTVSpec.onGroundQuiet) }
        }
        .foregroundStyle(SwiftlyTokens.Colors.textOnGlass.color)
        .multilineTextAlignment(.center)
        .frame(width: MusicTVSpec.besideWidth)
        .padding(.leading, MusicTVSpec.besideLeading)
        .padding(.top, top)
    }
}

// MARK: - Queue

/// **What comes next**: the heading and the coming songs; a press plays one now. The last row before the time bar fades out.
struct MusicTVQueue<Place: Hashable>: View {
    let now: NowPlayingSource
    let resting: Bool
    @FocusState.Binding var focus: Place?
    let row: (UInt64) -> Place

    var body: some View {
        let coming = now.queue.rows.filter { $0.place == .upcoming }
        if now.mirrored, let device = now.device {
            // The queue over there is not known here.
            MusicTVBesideLine(text: Text("Läuft auf „\(device.label)“"), top: MusicTVSpec.noQueueTop)
        } else if coming.isEmpty {
            MusicTVBesideLine(text: Text("Danach kommt nichts mehr"), top: MusicTVSpec.noQueueTop)
        } else {
            list(coming)
        }
    }

    private func list(_ coming: [QueueRow]) -> some View {
        ZStack(alignment: .topLeading) {
            Text("Als Nächstes (Warteschlange)")
                .font(MusicTVType.queueHeading)
                .foregroundStyle(SwiftlyTokens.Colors.textOnGlass.color)
                .lineLimit(1)
                .accessibilityAddTraits(.isHeader)
                .padding(.leading, MusicTVSpec.columnHead)
                .padding(.top, MusicTVSpec.queueTop)
            ScrollView(.vertical) {
                LazyVStack(spacing: MusicTVSpec.queueGap) {
                    ForEach(coming, id: \.entry) { song in
                        // At rest nothing can be pressed: the row alone, in its full colour and not as a locked button.
                        if resting {
                            MusicTVQueueRow(song: song).foregroundStyle(Theme.font).transition(.identity)
                        } else {
                            Button { now.onPlayFromQueue(song.entry) } label: { MusicTVQueueRow(song: song) }
                                .buttonStyle(.tvRow(tall: true))
                                .focused($focus, equals: row(song.entry))
                                .transition(.identity)
                        }
                    }
                }
            }
            .scrollIndicators(.hidden)
            // A focused row comes to rest above the fade.
            .contentMargins(.bottom, MusicTVSpec.queueFade, for: .scrollContent)
            .mask {
                let black = SwiftlyTokens.Colors.baseBlack.color
                VStack(spacing: 0) {
                    black
                    LinearGradient(stops: [.init(color: black, location: 0.45), .init(color: black.opacity(0.3), location: 0.75),
                                           .init(color: black.opacity(0), location: 1)], startPoint: .top, endPoint: .bottom)
                        .frame(height: MusicTVSpec.queueFade)
                }
            }
            .frame(height: MusicTVSpec.queueBottom - MusicTVSpec.queueRowsTop)
            .focusSection()
            .padding(.top, MusicTVSpec.queueRowsTop)
        }
        .frame(width: MusicTVSpec.queueWidth, alignment: .topLeading)
        .padding(.leading, MusicTVSpec.queueLeading)
    }
}

private struct MusicTVQueueRow: View {
    let song: QueueRow

    var body: some View {
        HStack(spacing: MusicTVSpec.cardWords) {
            Group {
                if song.cover == nil {
                    MusicTVNoCover(side: MusicTVSpec.queueCover)
                } else {
                    CoverImage(urls: song.cover, tintKey: nil, side: MusicTVSpec.queueCover)
                }
            }
            .clipShape(RoundedRectangle(cornerRadius: SwiftlyTVLook.rowCover, style: .continuous))
            VStack(alignment: .leading, spacing: 0) {
                Text(verbatim: song.title).font(MusicTVType.coverRowTitle)
                if let artist = song.artist, !artist.isEmpty {
                    Text(verbatim: artist).font(MusicTVType.queueSecond).opacity(MusicTVSpec.onGroundQuiet)
                }
            }
            .lineLimit(1)
            Spacer(minLength: 0)
            if let seconds = song.duration, seconds > 0 {
                Text(verbatim: PlayerClock.text(seconds)).font(MusicTVType.rowNumber).monospacedDigit().opacity(MusicTVSpec.onGroundQuiet)
            }
        }
        .padding(.leading, MusicTVSpec.columnHead)
        .padding(.trailing, MusicTVSpec.cardTrailing)
        .frame(height: MusicTVSpec.queueRow)
        .contentShape(Rectangle())
        .accessibilityElement(children: .combine)
    }
}
