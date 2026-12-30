import SwiftUI
import SwiftlyDesign
import SwiftlyMusicCore

/// Whether the "Abspielen auf" sheet stands. One flag the device buttons (mini player, Wiedergabe) set and the
/// root's sheet host reads; the host tells the core (`sheetOpen`), which polls the device list while it is open.
@MainActor
@Observable
final class DeviceSheetState {
    var isOpen = false
    /// The same list stands as a menu at its button (iPad and Mac); it brings the volume along as the sheet does.
    var inMenu = false
    func open() { isOpen = true }
}

/// **The "Abspielen auf" sheet**: one flat list of rows as the Player's sheets draw them. This device first, then the
/// other players of the account and the Sonos groups with their kind on the right, "AirPlay und Bluetooth" at the end. The
/// active one is in the accent with a check; a Sonos group that carries the sound brings its volume under the rows.
///
/// What it shows is one enum (`Phase`), derived in one place from the core's parts and the network path:
/// searching (nothing for 400 ms, then a spinner row), ready, only this device, offline, Navidrome (the server
/// passes only the queue on: no other devices to play on, just "Hier weiterhören" when one saved a queue).
struct DeviceSheetHost: View {
    @Bindable var state: DeviceSheetState
    let connect: ConnectModel
    let session: MusicSession

    var body: some View {
        Color.clear
            .allowsHitTesting(false)
            .swiftlySheet(opened: $state.isOpen) {
                DeviceSheetContent(connect: connect, session: session, close: { state.isOpen = false })
            }
            .onChange(of: state.isOpen) { _, open in connect.setSheetOpen(open) }
    }
}

extension DeviceListModel {
    /// A device with its kind on the right.
    struct Listed: Identifiable {
        let entry: DeviceEntry
        var kind: String?
        var id: String { entry.id }
    }

    /// The rows in their order: this device, the Sonos groups, the other players. The sheet and the wide layout's menu show the same.
    var listed: [Listed] {
        var out = [Listed(entry: thisEntry)]
        let sonos = sonosEntries.map { Listed(entry: $0, kind: "Sonos") }
        switch phase {
        case .ready:
            // Another music app or a browser is no Swiftly Music: it stands without a kind.
            let own = Set(rows.filter { $0.role == .swiftlyMusic }.map(\.session))
            out += sonos + swiftlyEntries.map { Listed(entry: $0, kind: own.contains($0.id) ? "Swiftly Music" : nil) }
        case .onlyThisDevice:
            out += sonos
        case .sharedQueue(let offer):
            out += elsewhereEntries.map { Listed(entry: $0) }
            if let offer { out.append(Listed(entry: savedQueueEntry(offer))) }
            // Sonos does not depend on the server's device list: its speakers show in every mode.
            out += sonos
        case .searching, .offline, .unreachable: break
        }
        return out
    }
}

private struct DeviceSheetContent: View {
    let connect: ConnectModel
    let session: MusicSession
    let close: () -> Void
    /// The list's logic is shared with the Mac popover (`DeviceListModel`); this view only lays it out as the sheet.
    @State private var model: DeviceListModel

    init(connect: ConnectModel, session: MusicSession, close: @escaping () -> Void) {
        self.connect = connect
        self.session = session
        self.close = close
        let pad = UIDevice.current.userInterfaceIdiom == .pad
        _model = State(initialValue: DeviceListModel(
            connect: connect, session: session, thisGlyph: pad ? "ipad" : "iphone",
            thisTitle: pad ? String(localized: "Dieses iPad") : String(localized: "Dieses iPhone"), close: close))
    }

    private typealias Row = DeviceListModel.Listed

    var body: some View {
        let rows = model.listed
        let motion = SwiftlyMotion.animation(.standard, reduceMotion: Theme.motionReduced)
        VStack(spacing: 0) {
            SwiftlySheetTitle(text: Text(verbatim: model.title))
            ForEach(rows) { row in
                VStack(spacing: 0) {
                    if row.id != rows.first?.id { SwiftlySheetLine() }
                    device(row)
                }
                .transition(.opacity)
            }
            if case .searching(spinner: true) = model.phase {
                SwiftlySheetLine()
                searchingRow
            }
            if let text = model.note { note(text) }
            SwiftlySheetLine()
            airPlayRow
            if rows.contains(where: { $0.entry.showsVolume }) {
                SwiftlySheetLine()
                SonosVolumeSlider(connect: connect, height: SwiftlyTokens.Size.rowPick)
                    .padding(.horizontal, Theme.edgeSpacing)
                    .transition(.opacity)
            }
            SwiftlySheetEnd(perform: close)
        }
        .animation(motion, value: model.phase)
        .animation(motion, value: connect.output.state)
        .animation(motion, value: model.rows)
        .task(id: session.online) { await model.waitForAnswer() }
        .onChange(of: connect.output.state) { old, new in model.follow(from: old, to: new) }
    }

    // MARK: Rows

    private func device(_ row: Row) -> some View {
        let entry = row.entry
        return SwiftlyRow(entry.active ? .listEntry : .action,
                          icon: entry.active ? nil : Image(icon: entry.icon, size: SwiftlyPartsTheme.rowIconSize),
                          title: Text(verbatim: entry.title), under: entry.sub.map { Text(verbatim: $0) },
                          value: entry.busy ? nil : row.kind.map { Text(verbatim: $0) }, selected: entry.active,
                          look: .musicSheet(entry: entry.active, chosen: entry.active),
                          action: entry.tappable ? { choose(entry) } : nil,
                          custom: { if entry.busy { LoadingSpinner().transition(.opacity).accessibilityLabel(Text("Verbinde…")) } })
    }

    private func choose(_ entry: DeviceEntry) {
        if !entry.active { SwiftlyHaptics.select() }
        entry.perform()
    }

    private var searchingRow: some View {
        SwiftlyRow(.action, title: Text("Sucht weitere Geräte …"), look: .musicSheet(), custom: { LoadingSpinner() })
            .transition(.opacity)
    }

    private func note(_ text: LocalizedStringKey) -> some View {
        VStack(alignment: .leading, spacing: 0) {
            Text(text)
                .growing(Theme.captionDefaultStep)
                .foregroundStyle(Theme.fontQuiet)
                .fixedSize(horizontal: false, vertical: true)
            if model.canRetry {
                Button("Erneut versuchen") { model.retry() }
                    .growing(Theme.bodyLargeStep)
                    .foregroundStyle(Theme.accent)
                    .frame(minHeight: SwiftlyTokens.Size.controlHeight)
                    .contentShape(Rectangle())
                    .buttonStyle(Theme.PressButton())
            }
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .padding(.horizontal, Theme.edgeSpacing)
        .padding(.vertical, SwiftlyTokens.Spacing.md)
        .transition(.opacity)
    }

    /// "AirPlay und Bluetooth": the system's own route picker lies invisibly over the row, so a tap opens the
    /// system list of speakers, headphones and Apple TVs (the sheet itself cannot list them).
    private var airPlayRow: some View {
        SwiftlyRow(.action, icon: Image(icon: "airplayvideo", size: SwiftlyPartsTheme.rowIconSize), title: Text("AirPlay und Bluetooth"),
                   look: .musicSheet())
            .overlay { AirPlayRoutePicker(tint: .clear, activeTint: .clear) }
            .accessibilityElement(children: .combine)
            .accessibilityAddTraits(.isButton)
    }
}
