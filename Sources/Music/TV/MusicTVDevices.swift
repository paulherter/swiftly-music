import SwiftUI
import SwiftlyDesign
import SwiftlyMusicCore

/// **"Abspielen auf" on Apple TV**: this television first, then what the core lists. Which devices, in which order and what a
/// press does is the list of the iPhone and the Mac (`DeviceListModel`); here it is only drawn.
struct MusicTVDevices: View {
    let connect: ConnectModel
    let session: MusicSession
    /// A device whose music this television shows was chosen.
    let takeOver: () -> Void
    @State private var model: DeviceListModel

    init(connect: ConnectModel, session: MusicSession, takeOver: @escaping () -> Void, close: @escaping () -> Void) {
        self.connect = connect
        self.session = session
        self.takeOver = takeOver
        _model = State(initialValue: DeviceListModel(connect: connect, session: session, thisGlyph: "tv", thisTitle: Self.here, close: close))
    }

    static var here: String { String(localized: "Dieser Fernseher") }

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            MusicTVMenuList(title: Text(verbatim: model.title), rows: rows) { _, row in row.perform() }
            if let note = model.note {
                Text(note)
                    .font(MusicTVType.menuValue)
                    .foregroundStyle(Theme.fontQuiet)
                    .padding(.horizontal, MusicTVSpec.menuInset)
                    .padding(.bottom, SwiftlyTokens.TV.Spacing.md)
            }
        }
        .onAppear { connect.setSheetOpen(true) }
        .onDisappear { connect.setSheetOpen(false) }
        .task(id: session.online) { await model.waitForAnswer() }
        .onChange(of: connect.output.state) { old, new in model.follow(from: old, to: new) }
    }

    private var rows: [MusicTVMenuRow] {
        var rows = [line(model.thisEntry)]
        let sonos = model.sonosEntries.map { line($0, kind: "Sonos") }
        switch model.phase {
        case .ready:
            // Another music app or a browser is no Swiftly Music: it stands without a kind.
            let own = Set(model.rows.filter { $0.role == .swiftlyMusic }.map(\.session))
            rows += sonos + model.swiftlyEntries.map { line($0, kind: own.contains($0.id) ? "Swiftly Music" : nil) }
        case .onlyThisDevice: rows += sonos
        case .sharedQueue(let offer):
            rows += model.elsewhereEntries.map { line($0) }
            if let offer { rows.append(line(model.savedQueueEntry(offer))) }
            rows += sonos
        case .searching(let spinner):
            if spinner { rows.append(MusicTVMenuRow(symbol: nil, title: Text("Sucht weitere Geräte …"), busy: true, enabled: false) {}) }
        case .offline, .unreachable: break
        }
        if model.canRetry { rows.append(MusicTVMenuRow(symbol: "arrow.clockwise", title: Text("Erneut versuchen")) { model.retry() }) }
        return rows
    }

    private func line(_ entry: DeviceEntry, kind: String? = nil) -> MusicTVMenuRow {
        MusicTVMenuRow(symbol: entry.icon, title: Text(verbatim: entry.title), detail: (kind ?? entry.sub).map { Text(verbatim: $0) },
                       selected: entry.active, busy: entry.busy, enabled: entry.tappable) {
            if entry.active, entry.id == connect.remote?.session { takeOver() } else { entry.perform() }
        }
    }
}

/// **What plays on another device**: its song, and the way to carry on here.
struct MusicTVTakeOver: View {
    let connect: ConnectModel
    let close: () -> Void
    /// Stays while the panel leaves and the device is already gone.
    @State private var last: RemotePart?

    var body: some View {
        let remote = connect.remote ?? last
        MusicTVPanel(width: MusicTVSpec.panelWidth) {
            VStack(alignment: .leading, spacing: SwiftlyTokens.TV.Spacing.xl) {
                HStack(spacing: SwiftlyTokens.TV.Spacing.lg) {
                    Group {
                        if let cover = remote?.song?.cover {
                            CoverImage(urls: cover, tintKey: nil, side: MusicTVSpec.panelCover)
                        } else {
                            MusicTVNoCover(side: MusicTVSpec.panelCover)
                        }
                    }
                    .clipShape(RoundedRectangle(cornerRadius: MusicTVSpec.panelCoverCorner, style: .continuous))
                    VStack(alignment: .leading, spacing: SwiftlyTokens.TV.Spacing.xs / 2) {
                        Text(verbatim: remote?.song?.title ?? "").font(MusicTVType.panelTitle).foregroundStyle(Theme.font)
                        if let artist = remote?.song?.artist { Text(verbatim: artist).font(MusicTVType.rowNumber).foregroundStyle(Theme.fontQuiet) }
                        if let remote { Text("Läuft auf „\(remote.device)“").font(MusicTVType.meta).foregroundStyle(Theme.accent) }
                    }
                    .lineLimit(1)
                }
                .accessibilityElement(children: .combine)
                MusicTVAnswers(confirm: Text("Hier weiterhören"), confirmFirst: true, cancel: close) {
                    connect.playHere()
                    close()
                }
            }
            .frame(maxWidth: .infinity, alignment: .leading)
            .padding(MusicTVSpec.panelInset)
        }
        .onChange(of: connect.remote, initial: true) { _, now in
            if let now { last = now } else { close() }
        }
    }
}

/// The core names the case and the device; these are the words on Apple TV.
enum MusicTVConnectWords {
    static func words(_ notice: ConnectNotice, here: Bool) -> String {
        switch notice {
        // The music never left this television: the core goes on by itself.
        case .notResponding(let device):
            here ? String(localized: "„\(device)“ antwortet nicht. Es geht hier weiter.") : String(localized: "\(device) antwortet nicht.")
        case .playsHere(let device): String(localized: "\(device) antwortet nicht. Die Musik spielt hier.")
        case .goneQueueReady(let device): String(localized: "\(device) ist weg. Die Musik wartet hier.")
        case .queueNotLoaded(let device): String(localized: "Die Warteschlange von \(device) ging nicht auf.")
        case .takenOver(let device): String(localized: "Auf \(device) läuft jetzt etwas anderes. Deine Musik wartet hier.")
        case .serverNotReachable(let device): String(localized: "\(device) kommt nicht an deinen Server.")
        case .nothingToPlay(let device): String(localized: "Spiel zuerst etwas, dann geht es auf \(device) weiter.")
        case .sonosNotPossible(let device): String(localized: "Mit dieser Anmeldung geht \(device) nicht.")
        }
    }
}
