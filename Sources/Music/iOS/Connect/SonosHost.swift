import AVFoundation
import MediaPlayer
import Network
import SwiftUI
import SwiftlyDesign
import SwiftlyMusicCore

/// **What the app does for Sonos, the core does the rest.** Three jobs live here because only the host can do them:
///
/// 1. `SonosDiscovery`: Bonjour (`_sonos._tcp`) finds speakers; each one is resolved to an IPv4 address and reported
///    with `sonosFound`, a vanished one with `sonosLost`.
/// 2. `SonosSilence`: while Sonos plays, the phone plays an inaudible loop, so iOS keeps the app running (lock screen,
///    Dynamic Island, the poll of the speaker in the background).
/// 3. `VolumeKeys`: while Sonos plays, the hardware volume buttons turn the speaker up and down.
/// `SonosHostView` ties them to the connect model; it shows nothing but the short volume sheet. (`SonosDiscovery` lives in Shared/Connect.)

// MARK: Silence

/// A half second of silence in an endless loop (8 kHz, mono). Only started while Sonos plays; it is the same
/// audio session as the player's (`.playback`, long-form, not mixable), so the app stays the Now Playing app.
@MainActor
final class SonosSilence {
    private var player: AVAudioPlayer?
    private(set) var isOn = false
    private var interrupted = false
    private var observers: [any NSObjectProtocol] = []

    init() {
        let center = NotificationCenter.default
        observers.append(center.addObserver(forName: AVAudioSession.interruptionNotification, object: nil, queue: .main) { [weak self] note in
            let raw = note.userInfo?[AVAudioSessionInterruptionTypeKey] as? UInt
            MainActor.assumeIsolated { self?.interruption(raw) }
        })
        observers.append(center.addObserver(forName: AVAudioSession.mediaServicesWereResetNotification, object: nil, queue: .main) { [weak self] _ in
            MainActor.assumeIsolated { self?.player = nil; self?.interrupted = false; if self?.isOn == true { self?.begin() } }
        })
    }

    /// Sonos plays (`true`) or not. Asking again re-checks that the loop really runs (the player's own session
    /// handling may have stopped the session right after the local engine ended).
    func set(_ on: Bool) {
        isOn = on
        if on { begin() } else { player?.pause() }
    }

    private func begin() {
        guard isOn, !interrupted else { return }
        let session = AVAudioSession.sharedInstance()
        do {
            try session.setCategory(.playback, mode: .default, policy: .longFormAudio, options: [])
            try session.setActive(true)
        } catch { return }
        if player == nil {
            guard let made = try? AVAudioPlayer(data: Self.silence, fileTypeHint: AVFileType.wav.rawValue) else { return }
            made.numberOfLoops = -1
            made.prepareToPlay()
            player = made
        }
        if player?.isPlaying != true { player?.play() }
    }

    private func interruption(_ raw: UInt?) {
        guard let raw, let kind = AVAudioSession.InterruptionType(rawValue: raw) else { return }
        switch kind {
        case .began: interrupted = true
        case .ended: interrupted = false; if isOn { begin() }
        @unknown default: break
        }
    }

    /// Half a second of silence as WAV, 8 kHz, mono, 16 bit.
    private static let silence: Data = {
        let rate: UInt32 = 8000
        let bytes = rate / 2 * 2
        var d = Data()
        func text(_ s: String) { d.append(contentsOf: Array(s.utf8)) }
        func u32(_ v: UInt32) { withUnsafeBytes(of: v.littleEndian) { d.append(contentsOf: $0) } }
        func u16(_ v: UInt16) { withUnsafeBytes(of: v.littleEndian) { d.append(contentsOf: $0) } }
        text("RIFF"); u32(36 + bytes); text("WAVE")
        text("fmt "); u32(16); u16(1); u16(1); u32(rate); u32(rate * 2); u16(2); u16(16)
        text("data"); u32(bytes)
        d.append(Data(count: Int(bytes)))
        return d
    }()
}

// MARK: Volume keys

/// iOS gives the volume buttons to no app. What works: an active audio session reports every press as a change of
/// `outputVolume`; the direction is enough, every press is one step at the speaker. The system volume is never set
/// (App Review 2.5.9): at the very top or bottom a press in that direction does not arrive.
@MainActor
final class VolumeKeys {
    var pressed: ((Int) -> Void)?
    private var observation: NSKeyValueObservation?

    var isListening: Bool { observation != nil }

    func listen() {
        guard observation == nil else { return }
        let session = AVAudioSession.sharedInstance()
        observation = session.observe(\.outputVolume, options: [.old, .new]) { [weak self] _, change in
            guard let new = change.newValue, let old = change.oldValue, new != old else { return }
            let direction = new > old ? 1 : -1
            Task { @MainActor in self?.pressed?(direction) }
        }
    }

    func stop() {
        observation?.invalidate()
        observation = nil
    }
}

/// An invisible `MPVolumeView` in the window keeps iOS from drawing its own volume bar over ours; the same clipped,
/// parked box as `SystemVolumeHost`, so its slider is never seen.
private struct VolumeBarHider: UIViewRepresentable {
    func makeUIView(context: Context) -> UIView { SystemVolumeHost.box() }

    func updateUIView(_ view: UIView, context: Context) {}
}

// MARK: The view that ties it together

@MainActor
@Observable
final class SonosHostState {
    var volumeSheetOpen = false
    /// Counts presses; the sheet closes itself 3 s after the last one.
    var presses = 0
    @ObservationIgnored let discovery = SonosDiscovery()
    @ObservationIgnored let silence = SonosSilence()
    @ObservationIgnored let keys = VolumeKeys()
}

/// Always attached next to the device sheet host. Shows nothing except the volume sheet.
struct SonosHostView: View {
    let connect: ConnectModel
    /// Owned once by AppCore: the root and the open player both attach this view, one at a time.
    private var state: SonosHostState { AppCore.shared.sonosHost }
    @Environment(\.scenePhase) private var scenePhase

    /// iPhone and iPad: the loop keeps the app running, the buttons are the speaker's. A Mac runs the app anyway, and its keys
    /// stay the Mac's own.
    private static let mobile = {
        #if targetEnvironment(macCatalyst)
        false
        #else
        true
        #endif
    }()

    private var onSonos: Bool { connect.sonosName != nil }
    private var playing: Bool { AppCore.shared.nowPlaying.source?.isPlaying == true }

    var body: some View {
        Color.clear
            .allowsHitTesting(false)
            .overlay(alignment: .topLeading) {
                if onSonos, Self.mobile { VolumeBarHider().frame(width: 1, height: 1).offset(x: SystemVolumeHost.away).allowsHitTesting(false) }
            }
            .swiftlySheet(opened: Binding(get: { state.volumeSheetOpen }, set: { state.volumeSheetOpen = $0 })) {
                SonosVolumeSheet(connect: connect, close: { state.volumeSheetOpen = false })
            }
            .task(id: ObjectIdentifier(connect)) {
                state.discovery.start(connect)
                state.keys.pressed = { [weak connect, weak state] direction in
                    guard let connect, let state, connect.sonosName != nil else { return }
                    connect.sonosVolumeStep(direction)
                    // The device sheet has its own volume row.
                    guard !AppCore.shared.deviceSheet.isOpen, !AppCore.shared.deviceSheet.inMenu else { return }
                    state.presses += 1
                    state.volumeSheetOpen = true
                }
            }
            .task(id: state.presses) {
                guard state.volumeSheetOpen, state.presses > 0 else { return }
                try? await Task.sleep(for: .seconds(3))
                if !Task.isCancelled { state.volumeSheetOpen = false }
            }
            // The slider and the buttons of the sheet itself keep it open too.
            .onChange(of: connect.output.volume) { if state.volumeSheetOpen { state.presses += 1 } }
            // Silence only while Sonos plays; re-checked a second later, after the local engine has let go of the session.
            .task(id: SilenceKey(onSonos: onSonos, playing: playing)) {
                let on = onSonos && playing && Self.mobile
                state.silence.set(on)
                if on {
                    try? await Task.sleep(for: .seconds(1))
                    if !Task.isCancelled { state.silence.set(true) }
                }
            }
            .onChange(of: onSonos, initial: true) { _, on in
                if on, Self.mobile { state.keys.listen() } else { state.keys.stop(); state.volumeSheetOpen = false }
            }
            .onChange(of: scenePhase) { _, phase in
                // The browser is cheap, but a backgrounded app has no business holding it unless Sonos plays.
                if phase == .active { state.discovery.start(connect) } else if !onSonos { state.discovery.stop() }
            }
    }

    private struct SilenceKey: Equatable { let onSonos: Bool; let playing: Bool }
}

/// The short volume sheet the buttons open, as the old app drew it: "Lautstärke", the group in accent, then minus, the slider
/// and plus.
private struct SonosVolumeSheet: View {
    let connect: ConnectModel
    let close: () -> Void

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            SwiftlySheetTitle(text: Text("Lautstärke"))
            HStack(spacing: 10) {   // token-lint: allow draft 9 glyph to group name
                Image(icon: "speaker.wave.2", size: 18)
                    .dynamicTypeSize(...DynamicTypeSize.large)
                    .frame(width: 24)
                Text(verbatim: connect.sonosName ?? "")
                    .growing(15, .semibold)   // token-lint: allow draft 9 group name
                    .lineLimit(1)
            }
            .foregroundStyle(Theme.accent)
            .padding(.horizontal, Theme.edgeSpacing)
            .padding(.bottom, 6)   // token-lint: allow draft 9 name to slider
            HStack(spacing: 6) {   // token-lint: allow draft 9 step buttons around the slider
                StepButton(icon: "minus", label: "Leiser") { connect.sonosVolumeStep(-1) }
                SonosVolumeSlider(connect: connect, height: 44)   // token-lint: allow touch target of the slider
                StepButton(icon: "plus", label: "Lauter") { connect.sonosVolumeStep(1) }
            }
            .padding(.horizontal, Theme.edgeSpacing - 6)   // token-lint: allow buttons sit 6 inside the edge
            .padding(.bottom, 8)   // token-lint: allow draft 9 slider to line
            SwiftlySheetLine()
            SwiftlySheetCancel(text: String(localized: "Abbrechen"), perform: close)
        }
    }
}

/// Minus and plus beside the slider: 44, round, one step above the raised card they sit on.
private struct StepButton: View {
    let icon: String
    let label: LocalizedStringKey
    let action: () -> Void

    var body: some View {
        Button {
            SwiftlyHaptics.tap(.light)
            action()
        } label: {
            Image(icon: icon, size: 17)
                .foregroundStyle(Theme.font)
                .frame(width: 44, height: 44)   // token-lint: allow touch target
                .background(Theme.pressedArea, in: Circle())
                .contentShape(Circle())
        }
        .buttonStyle(Theme.PressRow())
        .accessibilityLabel(Text(label))
    }
}

/// **The group volume slider**, in the shape of the seek bar: the track gets thicker while it is dragged and the knob grows.
/// Without a value (not asked yet) it stands pale. The glyph on the left is a small speaker, as in the old sheet.
///
/// It stands inside the scrolling device list, so the touch is taken over only after it has moved 8 pt, mostly
/// sideways (the Player's `TouchSlider` logic): a drag that committed on touch-down set the speakers to wherever a
/// scroll through the list happened to start, and `drag` stayed set when the scroll cancelled the gesture. The
/// finger's own state lives in a `@GestureState`, which the system resets on a cancel.
struct SonosVolumeSlider: View {
    let connect: ConnectModel
    var height: CGFloat = 28   // token-lint: allow default slider height
    var fill = Theme.accent
    @State private var drag: Double?
    /// Runs as long as a finger is down; reset by the system when it cancels the gesture (no `onEnded` then).
    @GestureState private var touched = false
    /// Whether this touch was taken over. `nil`: still open.
    @State private var adopted: Bool?
    /// The share when the drag was taken over: the knob moves by the finger's change, it never jumps to the finger.
    @State private var origin: Double = 0
    private static let decision: CGFloat = 8   // token-lint: allow adoption distance, same as the Player's seek bar

    private static let knob: CGFloat = 16   // token-lint: allow slider knob

    var body: some View {
        let value = drag ?? Double(connect.output.volume ?? 0) / 100
        let dragging = drag != nil
        HStack(spacing: 8) {   // token-lint: allow glyph to track
            Image(icon: "speaker.fill", size: 10)
                .foregroundStyle(Theme.fontQuiet)
                .accessibilityHidden(true)
            GeometryReader { geo in
                ZStack(alignment: .leading) {
                    Capsule().fill(Theme.line)
                        .frame(height: dragging ? 6 : 4)   // token-lint: allow seek-bar track height
                    Capsule().fill(fill)
                        .frame(width: max(geo.size.width * value, 0), height: dragging ? 6 : 4)   // token-lint: allow seek-bar track height
                    Circle().fill(Theme.font)
                        .frame(width: Self.knob, height: Self.knob)
                        .scaleEffect(dragging ? 1 : 12 / Self.knob)   // token-lint: allow resting knob size
                        .offset(x: (geo.size.width - Self.knob) * min(max(value, 0), 1))
                }
                .animation(SwiftlyMotion.animation(.quick, reduceMotion: Theme.motionReduced), value: dragging)
                .frame(maxHeight: .infinity)
                .contentShape(Rectangle())
                .gesture(DragGesture(minimumDistance: 0)
                    .updating($touched) { _, down, _ in down = true }
                    .onChanged { g in
                        guard connect.output.volume != nil || drag != nil else { return }
                        if adopted == nil {
                            let dx = abs(g.translation.width), dy = abs(g.translation.height)
                            guard max(dx, dy) >= Self.decision else { return }
                            adopted = dx > dy
                            guard adopted == true else { return }
                            origin = value
                            SwiftlyDragHaptics.shared.tap(.light)
                        }
                        guard adopted == true else { return }
                        let share = min(max(origin + g.translation.width / max(geo.size.width, 1), 0), 1)
                        // The end of the track is felt once on arrival, not on every step beyond it.
                        if share == 0 || share == 1, let drag, drag != share { SwiftlyDragHaptics.shared.tap(.light) }
                        drag = share
                        connect.sonosVolume(Int((share * 100).rounded()))
                    }
                    .onEnded { _ in letGo() })
            }
        }
        .frame(height: height)
        .onChange(of: touched) { _, down in
            // Cancelled by the system (the list scrolled): let go without a jump.
            if down { SwiftlyDragHaptics.shared.prepare() } else { letGo() }
        }
        .opacity(connect.output.volume == nil && drag == nil ? 0.4 : 1)
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(Text("Lautstärke"))
        .accessibilityValue(Text(verbatim: "\(Int(value * 100)) %"))
        .accessibilityAdjustableAction { direction in
            switch direction {
            case .increment: connect.sonosVolumeStep(1)
            case .decrement: connect.sonosVolumeStep(-1)
            @unknown default: break
            }
        }
    }

    private func letGo() {
        drag = nil
        adopted = nil
    }
}
