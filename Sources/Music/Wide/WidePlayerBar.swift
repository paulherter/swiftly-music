import SwiftlyDesign
import SwiftlyMusicCore
import SwiftUI

/// What the column on the right shows; the iPad's big player knows the last two.
enum WidePane: String { case song, lyrics, queue }

/// **The wide form of the floating player**: the mini player's glass, song on the left, transport and time in the middle, the
/// panes and the volume on the right. `WideBarRules` says what a narrow window leaves out; it then stands in "…", only the
/// volume stays in every width.
struct WidePlayerBar: View {
    let now: NowPlayingSource
    let rules: WideBarRules
    let width: CGFloat
    /// What the column shows while it stands: its glyph is lit. `nil`: no column, or the iPad's big player shows both.
    let shown: WidePane?
    /// The time line runs only while somebody sees it.
    let live: Bool
    /// Shared with the slider that stands over the bar (`WideVolumeOver`).
    let loudness: WideVolumeHover
    /// A tap on the song: its album on the Mac, the big player on the iPad.
    let open: () -> Void
    let toggle: (WidePane) -> Void
    let push: (MusicRoute) -> Void
    @State private var place = WideMenuPlace()
    private var volume: any WideVolumeSource { WideVolume(remote: now.device != nil) }

    private typealias M = WideBarMetric

    /// The middle block, the two times included.
    private var middle: CGFloat {
        // Beside the slider it takes what the right side leaves.
        if rules.slider, volume.value != nil { return min(M.middleMost, width - 2 * M.rightLeast) }
        return min(M.middleMost, width * (rules.extras ? M.middleShare : M.middleShareNarrow))
    }
    /// What is left beside it on each side.
    private var side: CGFloat { (width - middle) / 2 }
    private var shape: RoundedRectangle { RoundedRectangle(cornerRadius: SwiftlyCorner.area, style: .continuous) }

    var body: some View {
        let level = volume.value
        ZStack {
            HStack(spacing: 0) {
                song.frame(width: side, alignment: .leading)
                Spacer(minLength: 0)
                trailing(level).frame(width: side, alignment: .trailing)
            }
            center.frame(width: middle)
        }
        .frame(width: width, height: WideMetric.bar)
        .environment(\.wideMenuOver, place)
        .wideMenuPlace(place)
        .swiftlyMiniGlass(in: shape)
        .environment(\.swiftlyMiniVeil, SwiftlyMiniLook.musicVeil)
        .contentShape(shape)
        .dynamicTypeSize(...DynamicTypeSize.xLarge)   // fixed height: two lines up to this size
        .accessibilityElement(children: .contain)
        .accessibilityIdentifier("wide-player")
    }

    // MARK: Left

    @ViewBuilder private var song: some View {
        if WideMetric.desktop { words } else { block }
    }

    /// The Mac: the cover and two names, each a way of its own; everything else about the song is under a right click.
    private var words: some View {
        HStack(spacing: SwiftlyTokens.Spacing.md) {
            Button(action: open) { cover.contentShape(Rectangle()) }
                .buttonStyle(Theme.PressButton())
                .allowsHitTesting(now.albumId != nil)
                .accessibilityHidden(true)   // the title has the same way
            VStack(alignment: .leading, spacing: 0) {
                WideWord(way: now.albumId == nil ? nil : { _ in open() }) {
                    SongFade(value: now.titleLine, alignment: .leading, opaque: { _ in false }) { shown in
                        Text(verbatim: shown.id == now.id ? now.title : shown.text)
                            .growing(Theme.listTitleStep)
                            .foregroundStyle(PlayerInk.white)
                            .lineLimit(1)
                    }
                }
                .accessibilityLabel(Text(verbatim: now.title))
                .accessibilityHint(now.albumId == nil ? Text(verbatim: "") : Text("Öffnet das Album"))
                .accessibilityIdentifier("wide-player-song")
                if !now.artist.isEmpty {
                    WideWord(way: artistWay) {
                        Text(verbatim: now.artist)
                            .growing(Theme.captionDefaultStep)
                            .foregroundStyle(PlayerInk.quiet)
                            .lineLimit(1)
                    }
                    .accessibilityLabel(Text(verbatim: now.artist))
                    .accessibilityHint(artistWay == nil ? Text(verbatim: "") : Text("Öffnet den Künstler"))
                    .accessibilityIdentifier("wide-player-artist")
                }
            }
            // The plus follows the words; a long title ends before it.
            MusicPlusButton(id: now.id, on: now.isFavorite, glyph: M.right, side: M.box, disc: true) { now.toggleFavorite() }
            Spacer(minLength: 0)
        }
        .padding(.leading, M.coverLead)
        .padding(.trailing, SwiftlyTokens.Spacing.md)
        .frame(maxHeight: .infinity)
        .contentShape(Rectangle())
        .swiftlyPressMenu(shape: .small) { WidePlayerEntries(now: now, heart: false, extras: !rules.extras, push: push) }
    }

    /// Several artists: which one, in a menu clear of the bar.
    private var artistWay: ((CGRect) -> Void)? {
        let artists = now.artists
        if !ArtistPick.reachable(artists).isEmpty { return { WideMenus.artists(artists, at: $0) { push(.artist(id: $0)) } } }
        return now.artistId.map { id in { _ in push(.artist(id: id)) } }
    }

    private var block: some View {
        HStack(spacing: 0) {
            Button(action: open) {
                HStack(spacing: SwiftlyTokens.Spacing.md) {
                    cover
                    VStack(alignment: .leading, spacing: 0) {
                        SongFade(value: now.titleLine, alignment: .leading, opaque: { _ in false }) { shown in
                            Text(verbatim: shown.id == now.id ? now.title : shown.text)
                                .growing(Theme.listTitleStep)
                                .foregroundStyle(PlayerInk.white)
                                .lineLimit(1)
                        }
                        Text(verbatim: rules.named ? now.artist : now.device?.label ?? now.artist)   // with room the name stands on the right
                            .growing(Theme.captionDefaultStep)
                            .foregroundStyle(PlayerInk.quiet)
                            .lineLimit(1)
                    }
                    .frame(maxWidth: .infinity, alignment: .leading)
                }
                .contentShape(Rectangle())
            }
            .buttonStyle(Theme.PressButton(.wide))
            .accessibilityLabel(Text(verbatim: [now.title, now.artist].filter { !$0.isEmpty }.joined(separator: ", ")))
            .accessibilityHint(Text("Wiedergabe öffnen"))
            .accessibilityIdentifier("wide-player-song")
            if rules.heart {
                MusicPlusButton(id: now.id, on: now.isFavorite, glyph: M.small, side: SwiftlyTokens.Size.controlHeight, disc: true) { now.toggleFavorite() }
            }
            WideBarMenu(now: now, rules: rules, push: push)
        }
        .padding(.leading, M.coverLead)
    }

    private var cover: some View {
        SongFade(value: now.coverValue, opaque: { $0.image != nil }) { song in
            SheetCover(image: song.image, glyph: song.pending ? nil : M.coverGlyph)
                .frame(width: M.cover, height: M.cover)
        }
        .frame(width: M.cover, height: M.cover)
        .clipShape(RoundedRectangle(cornerRadius: SwiftlyTokens.Radius.tile, style: .continuous))
        .accessibilityHidden(true)
    }

    // MARK: Middle

    private var center: some View {
        ZStack(alignment: .top) {
            WideSeek(now: now, live: live, slot: M.timeSlot, gap: SwiftlyTokens.Spacing.xs)
                .frame(height: M.touch)
                .offset(y: M.timeMiddle - M.touch / 2)
            // Over the line's touch area: where both reach, the buttons win.
            HStack(spacing: 0) {
                if rules.extras {
                    WideBarButton(symbol: "shuffle", label: Text("Zufall"), glyph: M.small, on: now.shuffle) { now.toggleShuffle() }
                        .accessibilityValue(now.shuffle ? Text("An") : Text("Aus"))
                        .padding(.trailing, M.outerGap)
                }
                WideTransport(now: now, skip: M.skip, play: M.play, box: M.box, step: M.step)
                if rules.extras {
                    WideBarButton(symbol: now.repeatMode == .one ? "repeat.1" : "repeat", label: Text("Wiederholen"),
                                  glyph: M.small, on: now.repeatMode != .off) { now.cycleRepeat() }
                        .accessibilityValue(now.repeatMode == .one ? Text("Eins") : now.repeatMode == .off ? Text("Aus") : Text("Alle"))
                        .padding(.leading, M.outerGap)
                }
            }
            .frame(height: M.box)
            .offset(y: M.buttonsMiddle - M.box / 2)
        }
        .frame(height: WideMetric.bar, alignment: .top)
    }

    // MARK: Right

    private func trailing(_ level: WideVolumeValue?) -> some View {
        HStack(spacing: M.rightGap) {
            // As under the phone's transport: lyrics, queue, device. A second click leads back to the song.
            WideBarButton(symbol: "music.mic", label: Text("Songtext"), glyph: M.right, on: shown == .lyrics) { toggle(.lyrics) }
                .accessibilityIdentifier("wide-player-lyrics")
            WideBarButton(symbol: "music.note.list", label: Text("Warteschlange"), glyph: M.right, on: shown == .queue) { toggle(.queue) }
                .accessibilityIdentifier("wide-player-queue")
            WideDeviceButton(now: now, named: rules.named)
            if let level {
                if rules.slider {
                    WideVolumeSlider(value: level, set: volume.set, mute: volume.toggleMute)
                } else {
                    WideLoudspeaker(value: level, set: volume.set, mute: volume.toggleMute, hover: loudness)
                }
            }
        }
        .padding(.trailing, M.buttonsTrail)
    }
}

/// A name in the bar that opens its page: a line under it while the pointer is on it, nothing else. Without a way it is a word.
struct WideWord<Label: View>: View {
    let way: ((CGRect) -> Void)?
    @ViewBuilder let label: () -> Label
    @State private var over = false
    @State private var place = WideMenuPlace()
    @Environment(\.wideMenuOver) private var bar
    @Environment(\.swiftlyGlobalScale) private var scale

    var body: some View {
        if let way {
            Button { way(bar.anchor(place.frame, scale: scale)) } label: {
                label()
                    .overlay(alignment: .bottom) {
                        PlayerInk.quiet.frame(height: 1).opacity(over ? 1 : 0)   // token-lint: allow the line under a link
                    }
                    .contentShape(Rectangle())
            }
            .buttonStyle(Theme.PressButton())
            .onHover { over = $0 }
            .wideMenuPlace(place)
        } else {
            label()
        }
    }
}

/// **The right click on the song in the bar**: playlist, mix, download, the ways on, sleep timer and equalizer; shuffle,
/// repeat and the plus where the bar has no room for them. The system's own menu, as on every row and tile. Read when it opens.
struct WidePlayerEntries: View {
    let now: NowPlayingSource
    let heart: Bool
    let extras: Bool
    let push: (MusicRoute) -> Void

    var body: some View {
        let entries = WideMenus.entries(now, heart: heart, extras: extras, open: { push($0) })
        ForEach(entries.groups.indices, id: \.self) { at in
            if at > 0 { Divider() }
            ForEach(entries.groups[at], id: \.id) { row in
                if case .action(let id, let label, let symbol, _) = row {
                    if entries.lit.contains(id) {
                        Toggle(isOn: Binding(get: { true }, set: { _ in entries.runs[id]?() })) { Text(verbatim: label) }
                    } else {
                        SwiftlyMenuEntry(Text(verbatim: label), symbol: symbol, destructive: false) { entries.runs[id]?() }
                    }
                }
            }
        }
        Divider()
        if let menu = now.sleepMenu() {
            Menu {
                ForEach(menu.options.indices, id: \.self) { at in
                    let option = menu.options[at]
                    Toggle(isOn: Binding(get: { option.selected }, set: { _ in now.onSleep(option.choice) })) { Text(verbatim: option.label) }
                }
            } label: { Text("Einschlaf-Timer") }
        }
        let settings = AppCore.shared.session.settings
        Menu {
            ForEach(settings.eqPresets.indices, id: \.self) { at in
                let preset = settings.eqPresets[at]
                Toggle(isOn: Binding(get: { preset == settings.part.eqPreset }, set: { _ in settings.setEqPreset(preset) })) {
                    Text(verbatim: EqualizerScreen.presetName(preset))
                }
            }
        } label: { Text("Equalizer") }
    }
}

/// The measures inside the floating player (template).
@MainActor
enum WideBarMetric {
    static let cover: CGFloat = 56   // token-lint: allow template: cover of the bar
    /// The cover's corner follows the bar's.
    static let coverLead = SwiftlyTokens.Spacing.sm
    static let coverGlyph: CGFloat = 20        // token-lint: allow glyph of a missing cover in this size
    static let middleMost: CGFloat = 480       // token-lint: allow template: middle block
    static let middleShare: CGFloat = 0.4      // token-lint: allow template: middle block
    static let middleShareNarrow: CGFloat = 0.34   // token-lint: allow template: middle block in a narrow window
    static let buttonsMiddle: CGFloat = 25     // token-lint: allow template: buttons from the top
    static let timeMiddle: CGFloat = 51        // token-lint: allow template: time line from the top
    static let timeSlot: CGFloat = 36          // token-lint: allow template: room of a time
    static let touch = SwiftlyTokens.Size.controlHeight
    static let box = SwiftlyTokens.Size.playerGlass
    static let small: CGFloat = 18             // token-lint: allow template: heart, shuffle, repeat
    static let skip: CGFloat = 22              // token-lint: allow template: previous, next
    static let play: CGFloat = WideMetric.desktop ? 27 : 26              // token-lint: allow template: play
    static let right: CGFloat = 20             // token-lint: allow template: panes and devices
    static let step: CGFloat = WideMetric.desktop ? 48 : 54              // token-lint: allow template: middle to middle of the transport
    /// Shuffle and repeat stand 50 from previous and next.
    static let outerGap: CGFloat = (WideMetric.desktop ? 48 : 50) - box    // token-lint: allow template: middle to middle
    static let rightGap = SwiftlyTokens.Spacing.xs   // 44 from middle to middle
    static let buttonsTrail: CGFloat = 16      // token-lint: allow template: last glyph 36 from the edge
    static let slider: CGFloat = 84            // token-lint: allow template: volume
    /// The volume's number over the knob, inside the bar.
    static let percentRise: CGFloat = 20      // token-lint: allow number over the knob
    static let sliderOver: CGFloat = 120       // token-lint: allow slider over the loudspeaker
    /// The right side with the slider: lyrics, queue, this device, loudspeaker. Another device, with a longer name, has no slider beside it.
    static let rightLeast = 3 * box + (WideMetric.desktop ? deviceHere : box) + 3 * rightGap + slider + buttonsTrail
    static let deviceHere: CGFloat = 84        // token-lint: allow glyph, "Mac" and margins
    /// The device with its name.
    static let deviceMost: CGFloat = 190       // token-lint: allow template: name of 140, glyph and margins
}

/// A bare glyph of the floating player, in the accent while what it stands for is on: the big player's round button
/// (`SwiftlyPlayerGlyphButton`) at the bar's glyph sizes.
struct WideBarButton: View {
    let symbol: String
    let label: Text
    let glyph: CGFloat
    var on = false
    let action: () -> Void

    var body: some View {
        SwiftlyPlayerGlyphButton(symbol: symbol, label: label, form: .circle, optical: glyph / SwiftlyPlayerTheme.capsuleGlyph,
                                 ink: on ? Theme.accent : nil, icon: PlayerInk.icon, action: action)
            .modifier(WideTip(text: label))
            .animation(SwiftlyMotion.animation(.toggle, reduceMotion: Theme.motionReduced), value: on)
            .accessibilityAddTraits(on ? .isSelected : [])
    }
}

/// The name of a glyph, shown while the pointer rests on it (Mac).
struct WideTip: ViewModifier {
    let text: Text

    func body(content: Content) -> some View {
        if WideMetric.desktop { content.help(text) } else { content }
    }
}

/// Previous, play or pause, next, in one size for the bar and another for the big player.
struct WideTransport: View {
    let now: NowPlayingSource
    let skip: CGFloat
    let play: CGFloat
    let box: CGFloat
    /// From middle to middle.
    let step: CGFloat

    var body: some View {
        let waiting = now.phase == .loading
        HStack(spacing: step - box) {
            SwiftlyPlayerTransportButton(symbol: "backward.end.fill", size: skip, box: box, label: Text("Vorheriger Titel"),
                                         pointer: WideMetric.desktop, ink: PlayerInk.white, icon: PlayerInk.icon) { now.previous() }
            SwiftlyPlayerTransportButton(symbol: now.isPlaying ? "pause.fill" : "play.fill", size: play, box: box,
                                         label: waiting ? Text("Lädt") : now.isPlaying ? Text("Pause") : Text("Abspielen"), swapQuickly: true,
                                         pointer: WideMetric.desktop, seeThrough: waiting, ink: PlayerInk.white, icon: PlayerInk.icon) { now.togglePlay() }
                .overlay { if waiting { LoadingSpinner().allowsHitTesting(false).accessibilityHidden(true) } }
            SwiftlyPlayerTransportButton(symbol: "forward.end.fill", size: skip, box: box, label: Text("Nächster Titel"),
                                         pointer: WideMetric.desktop, ink: PlayerInk.white, icon: PlayerInk.icon) { now.next() }
        }
        .environment(\.swiftlyPlayerSoftSwap, true)
    }
}

/// Loudspeaker and slider. The loudspeaker mutes; muted, both stand grey.
private struct WideVolumeSlider: View {
    let value: WideVolumeValue
    let set: (Double) -> Void
    let mute: () -> Void

    var body: some View {
        HStack(spacing: 0) {
            WideMuteButton(value: value, mute: mute)
            WideVolumeTrack(value: value, width: WideBarMetric.slider, set: set)
        }
    }
}

/// Muted is said by the grey and to VoiceOver; the icon set has no struck-out loudspeaker yet.
private struct WideMuteButton: View {
    let value: WideVolumeValue
    let mute: () -> Void

    var body: some View {
        WideBarButton(symbol: "speaker.wave.2", label: value.muted ? Text("Ton an") : Text("Ton aus"), glyph: WideBarMetric.right, action: mute)
            .opacity(value.muted ? SwiftlyTokens.State.disabledOpacity : 1)
    }
}

/// The line of the volume.
private struct WideVolumeTrack: View {
    let value: WideVolumeValue
    let width: CGFloat
    let set: (Double) -> Void
    @GestureState private var held = false
    @State private var stepped = 0
    @State private var recent = false
    private var changes: Bool { held || recent }
    private static let knob: CGFloat = 12   // token-lint: allow the knob of a small slider, as the Sonos volume at rest
    private static let line: CGFloat = 3    // token-lint: allow a thin line under a knob

    var body: some View {
        let share = min(max(value.volume, 0), 1)
        let ink = value.muted ? SwiftlyTokens.Colors.textTertiary.color : PlayerInk.white
        let way = width - Self.knob
        ZStack(alignment: .leading) {
            Capsule().fill(SwiftlyTokens.Colors.progressTrack.color).frame(height: Self.line)
            Capsule().fill(ink).frame(width: way * share + Self.knob / 2, height: Self.line)
            Circle().fill(ink).frame(width: Self.knob, height: Self.knob)
                // The number stands over the knob only while the volume changes.
                .overlay {
                    Text(share, format: .percent.precision(.fractionLength(0)))
                        .growing(Theme.captionDefaultStep.size, .semibold)
                        .monospacedDigit()
                        .foregroundStyle(ink)
                        .fixedSize()
                        .offset(y: -WideBarMetric.percentRise)
                        .opacity(changes ? 1 : 0)
                        .animation(SwiftlyMotion.animation(.toggle, reduceMotion: Theme.motionReduced), value: changes)
                }
                .offset(x: way * share)
        }
        .frame(width: width, height: WideBarMetric.touch)
        .contentShape(Rectangle())
        // The knob's middle follows the pointer.
        .gesture(DragGesture(minimumDistance: 0)
            .updating($held) { _, held, _ in held = true }
            .onChanged { set(min(max(($0.location.x - Self.knob / 2) / way, 0), 1)) })
        .onChange(of: value.volume) { stepped += 1 }
        .task(id: stepped) {
            guard stepped > 0 else { return }
            recent = true
            try? await Task.sleep(for: .seconds(1))   // token-lint: allow the number stays a moment after the last step
            if !Task.isCancelled { recent = false }
        }
        .accessibilityElement()
        .modifier(WideVolumeSteps(value: value, set: set))
    }
}

/// The volume to VoiceOver: its name, its value and a step up and down.
private struct WideVolumeSteps: ViewModifier {
    let value: WideVolumeValue
    let set: (Double) -> Void
    private static let step = 0.1   // token-lint: allow one step of the keyboard and VoiceOver

    func body(content: Content) -> some View {
        content
            .accessibilityLabel(Text("Lautstärke"))
            .accessibilityValue(Text(value.volume, format: .percent.precision(.fractionLength(0))))
            .accessibilityAdjustableAction { way in
                switch way {
                case .increment: set(min(value.volume + Self.step, 1))
                case .decrement: set(max(value.volume - Self.step, 0))
                @unknown default: break
                }
            }
    }
}

/// Whether the slider over the loudspeaker is up: while the pointer is on either of them, and a moment longer for the way between.
@MainActor
@Observable
final class WideVolumeHover {
    private(set) var up = false
    @ObservationIgnored private var going: Task<Void, Never>?

    #if DEBUG
    /// `-MusicProofVolume 1`: up without a pointer, for a picture.
    static let proof = UserDefaults.standard.bool(forKey: "MusicProofVolume")
    #endif

    func pointer(on: Bool) {
        going?.cancel()
        #if DEBUG
        if Self.proof { print("[music-ui] volume hover \(on)"); up = true; return }
        #endif
        if on { up = true; return }
        going = Task {
            try? await Task.sleep(for: .milliseconds(250))   // token-lint: allow the pointer's way from one to the other
            if !Task.isCancelled { up = false }
        }
    }
}

/// **The volume where the slider has no room**: the loudspeaker mutes, the pointer on it brings the slider up over it.
private struct WideLoudspeaker: View {
    let value: WideVolumeValue
    let set: (Double) -> Void
    let mute: () -> Void
    let hover: WideVolumeHover

    var body: some View {
        WideMuteButton(value: value, mute: mute)
            .onHover { hover.pointer(on: $0) }
            .modifier(WideVolumeSteps(value: value, set: set))
            .accessibilityAction { mute() }
            .accessibilityIdentifier("wide-player-loudspeaker")
            #if DEBUG
            .onAppear { if WideVolumeHover.proof { hover.pointer(on: true) } }
            #endif
    }
}

/// The slider over the loudspeaker, on the floating player's glass.
private struct WideVolumePanel: View {
    let value: WideVolumeValue
    let set: (Double) -> Void
    let hover: WideVolumeHover
    /// From the player's right edge to the loudspeaker's.
    let trail: CGFloat

    var body: some View {
        ZStack {
            if hover.up {
                WideVolumeTrack(value: value, width: WideBarMetric.sliderOver, set: set)
                    .padding(.horizontal, SwiftlyTokens.Spacing.lg)
                    .swiftlyMiniGlass(in: Capsule(), tint: nil)
                    .contentShape(Capsule())
                    .onHover { hover.pointer(on: $0) }
                    .transition(.opacity)
            }
        }
        .animation(SwiftlyMotion.animation(.toggle, reduceMotion: Theme.motionReduced), value: hover.up)
        .frame(height: WideBarMetric.touch)
        .padding(.trailing, trail)
        .offset(y: -WideBarMetric.touch - SwiftlyTokens.Spacing.sm)
    }
}

/// The slider over the loudspeaker, wherever the floating player has it. Put it over the player from outside: the player's own
/// shape cuts off everything that stands out of it.
struct WideVolumeOver: View {
    let remote: Bool
    let rules: WideBarRules
    let hover: WideVolumeHover

    var body: some View {
        let volume = WideVolume(remote: remote)
        if let level = volume.value, !rules.slider {
            WideVolumePanel(value: level, set: volume.set, hover: hover, trail: rules.capsule ? 0 : WideBarMetric.buttonsTrail)
        }
    }
}

/// The loudspeaker beside the capsule of the smallest window.
struct WideCapsuleVolume: View {
    let remote: Bool
    let height: CGFloat
    let hover: WideVolumeHover

    var body: some View {
        let volume = WideVolume(remote: remote)
        if let level = volume.value {
            WideLoudspeaker(value: level, set: volume.set, mute: volume.toggleMute, hover: hover)
                .frame(width: height, height: height)
                .swiftlyMiniGlass(in: Circle(), tint: nil)
        }
    }
}

/// **"…" of the floating player**: what a narrow window left out, the ways on from the song, sleep timer and equalizer.
private struct WideBarMenu: View {
    let now: NowPlayingSource
    let rules: WideBarRules
    let push: (MusicRoute) -> Void

    var body: some View {
        WideMenuButton(style: Theme.PressButton(), proof: "player", open: { anchor in
            WideMenus.player(now, heart: !rules.heart, extras: !rules.extras, at: anchor, edge: .middle) { push($0) }
        }) {
            Image(icon: "ellipsis", size: WideBarMetric.right)
                .font(.app(size: WideBarMetric.right))
                .foregroundStyle(PlayerInk.white)
                .frame(maxWidth: .infinity, maxHeight: .infinity)
                .contentShape(Rectangle())
                .accessibilityLabel(Text("Mehr"))
        }
        .frame(width: SwiftlyTokens.Size.playerGlass, height: SwiftlyTokens.Size.controlHeight)
        .accessibilityIdentifier("wide-player-more")
    }
}
