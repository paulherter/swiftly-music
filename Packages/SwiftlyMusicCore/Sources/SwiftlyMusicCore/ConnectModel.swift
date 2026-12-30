import Foundation
import Observation

/// The `@MainActor @Observable` adapter of `ConnectVm` ("Abspielen auf"): the device list, where the sound comes out,
/// the other device mirrored as a player, and the notice. The core words nothing here except the device labels; the
/// host words the sheet and the notices.
///
/// The host sends `start` once after sign-in and the player's restore, `foreground` from the scene phase,
/// `setSheetOpen` while the sheet stands (the core then polls the list every 3 s), and the player buttons go to
/// `control` while `remote` is set.
@MainActor
@Observable
public final class ConnectModel {
    public private(set) var devices: DevicesPart
    public private(set) var output: OutputPart
    /// The other device as a player; `nil` while this device plays.
    public private(set) var remote: RemotePart?
    public private(set) var notice: ConnectNotice?
    /// How many times the device list rang since the sheet opened: the host shows "searching" until the first answer.
    public private(set) var listAnswers = 0

    #if DEBUG
    /// A scripted state (`debugSonos`, `debugMirror`) stays put: the core's own answers no longer overwrite it.
    @ObservationIgnored public var debugFrozen = false
    #endif

    @ObservationIgnored public let vm: ConnectVm
    @ObservationIgnored private let socket: URLSessionConnectSocket
    @ObservationIgnored private var seen: UInt64

    init(vm: ConnectVm, socket: URLSessionConnectSocket) {
        self.vm = vm
        self.socket = socket
        self.seen = vm.version()
        self.devices = vm.devices()
        self.output = vm.output()
        self.remote = vm.remote()
        self.notice = vm.notice()
    }

    // MARK: Intents

    public func start() { vm.send(intent: .start) }
    public func stop() { vm.send(intent: .stop) }
    public func foreground(_ front: Bool) { vm.send(intent: .foreground(front: front)) }
    public func setSheetOpen(_ open: Bool) {
        if open { listAnswers = 0 }
        vm.send(intent: .sheetOpen(open: open))
    }
    public func playOn(session: String) { vm.send(intent: .playOn(session: session)) }
    public func playHere() { vm.send(intent: .playHere) }
    public func release() { vm.send(intent: .release) }
    public func control(_ control: RemoteControl) { vm.send(intent: .remote(control: control)) }
    public func takeOverSavedQueue() { vm.send(intent: .takeOverSavedQueue) }
    public func refreshSavedQueue() { vm.send(intent: .refreshSavedQueue) }
    /// Navidrome: on pause and when the app leaves the front.
    public func saveQueue() { vm.send(intent: .saveQueue) }
    /// "Nochmal" of the unreachable state: a fresh look at the device list.
    public func retryDevices() { vm.send(intent: .retryDevices) }
    /// The heart of the mirrored song (the other device's song, not this device's).
    public func toggleRemoteFavourite() { vm.send(intent: .toggleRemoteFavourite) }
    public func dismissNotice() { vm.send(intent: .dismissNotice) }

    // MARK: Sonos (the host finds the speakers, the core does the rest)

    /// A speaker answered Bonjour at `host:port` (plain IP).
    public func sonosFound(host: String, port: UInt16, name: String) { vm.sonosFound(host: host, port: port, name: name) }
    /// The speaker reported with `sonosFound` is gone.
    public func sonosLost(host: String, port: UInt16) { vm.sonosLost(host: host, port: port) }
    /// The group volume, 0...100 (the slider).
    public func sonosVolume(_ value: Int) { vm.send(intent: .sonosVolume(value: Int32(min(max(value, 0), 100)))) }
    /// One hardware key press: `1` louder, `-1` quieter.
    public func sonosVolumeStep(_ direction: Int) { vm.send(intent: .sonosVolumeStep(direction: Int32(direction.signum()))) }

    /// The Sonos group the sound comes out of, `nil` otherwise.
    public var sonosName: String? {
        if case .sonos(_, let name, _) = output.state { return name }
        return nil
    }
    /// How many speakers the active group has (1 for a single one).
    public var sonosSpeakers: Int {
        if case .sonos(_, _, let n) = output.state { return Int(n) }
        return 0
    }

    /// The position of the mirrored song in seconds now, on the core's own clock, kept inside `0...duration`.
    public func remotePosition() -> Double {
        guard let remote else { return 0 }
        let anchor = remote.anchor
        let value = anchor.pos + anchor.rate * (vm.monoNow() - anchor.monoAt)
        return min(max(value, 0), remote.song?.duration ?? .infinity)
    }

    /// Returns when the calling Task is cancelled.
    public func observe() async {
        let devicesBit = partConnectDevices()
        let outputBit = partConnectOutput()
        let remoteBit = partConnectRemote()
        let noticeBit = partConnectNotice()
        await observeChanges(from: seen, changed: { [vm] seen in try await vm.changed(seen: seen) }) { change in
            #if DEBUG
            if debugFrozen { return }
            #endif
            if change.parts & devicesBit != 0 {
                devices = vm.devices()
                listAnswers += 1
            }
            if change.parts & outputBit != 0 { output = vm.output() }
            if change.parts & remoteBit != 0 { remote = vm.remote() }
            if change.parts & noticeBit != 0 { notice = vm.notice() }
        }
    }
}

/// The scripted stand-in for a second device (DEBUG launches only): `ConnectModel` shows what a real session would
/// deliver. Never used by a release build.
#if DEBUG
extension ConnectModel {
    /// The sheet's "server does not answer" state, as the core would deliver it after three failed polls.
    public func debugUnreachable() {
        devices = DevicesPart(control: .full, devices: devices.devices, savedQueue: nil, playingElsewhere: [], unreachable: true)
    }

    /// Two scripted Sonos groups, the first one active (the proof run has no speaker in the network).
    public func debugSonos(active: Bool) {
        debugFrozen = true
        output = OutputPart(
            state: active ? .sonos(session: "sonos:debug-1", name: "Kitchen + 1", speakers: 2) : .thisDevice,
            thisDevice: output.thisDevice, control: .full, volume: active ? 32 : nil)
        devices = DevicesPart(
            control: .full,
            devices: [
                DeviceRow(session: "", label: output.thisDevice, role: .thisDevice, kind: .phone, active: !active, playing: false, song: nil),
                DeviceRow(session: "sonos:debug-1", label: "Kitchen + 1", role: .sonos, kind: .unknown, active: active, playing: active, song: nil),
                DeviceRow(session: "sonos:debug-2", label: "Living room", role: .sonos, kind: .unknown, active: false, playing: false, song: nil),
            ],
            savedQueue: nil, playingElsewhere: [], unreachable: false)
    }

    public func debugMirror(device: String, kind: DeviceKind, song: RemoteSong, playing: Bool, position: Double) {
        remote = RemotePart(
            session: "debug", device: device, kind: kind, phase: playing ? .playing : .paused, song: song,
            anchor: PositionAnchor(pos: position, rate: playing ? 1 : 0, monoAt: vm.monoNow()), queue: [], current: nil,
            repeat: .off, shuffle: false, volume: 0.6)
        output = OutputPart(
            state: .remote(session: "debug", name: device, kind: kind), thisDevice: output.thisDevice, control: .full, volume: nil)
        devices = DevicesPart(
            control: .full,
            devices: [
                DeviceRow(session: "", label: output.thisDevice, role: .thisDevice, kind: .phone, active: false, playing: false, song: nil),
                DeviceRow(session: "mac", label: "MacBook Air", role: .swiftlyMusic, kind: .computer, active: false, playing: false, song: nil),
                DeviceRow(session: "debug", label: device, role: .other, kind: kind, active: true, playing: playing, song: song.title),
            ],
            savedQueue: nil, playingElsewhere: [], unreachable: false)
    }
}
#endif
