import SwiftlyDesign
import SwiftlyMusicCore
import SwiftUI

/// One entry of a page's menu. A new `group` begins under a line.
struct WideAction {
    let symbol: String
    let title: String
    var group = 0
    var destructive = false
    let run: () -> Void

    /// The same entry for the sheet from below (VoiceOver, the largest type sizes).
    var sheet: SwiftlySheetAction { SwiftlySheetAction(symbol: symbol, title: Text(verbatim: title), cautionary: destructive, perform: run) }
}

/// **What the menus of the wide layout offer**, each opened at the button given.
@MainActor
enum WideMenus {
    private static var state: WideMenuState { .shared }

    /// "…" of a song.
    static func song(_ actions: SongActions, at anchor: CGRect) {
        state.open(at: anchor) { _ in
            WideMenuLevel(rows: actions.rows(grouped: true)) { id in state.leave { actions.run(id) } }
        }
    }

    /// The profile picture (Mac): the accounts of this device, one more, the settings and signing out.
    static func profile(at anchor: CGRect, settings: @escaping @MainActor () -> Void) {
        let session = AppCore.shared.session
        state.open(at: anchor, width: WideMetric.menuProfile) { _ in
            let rows = session.accounts.rows
            return WideMenuLevel(
                rows: [.divider, .action(id: "add", label: String(localized: "Konto hinzufügen"), symbol: "plus"),
                       .action(id: "settings", label: String(localized: "Einstellungen"), symbol: "gearshape"),
                       .divider, .action(id: "out", label: String(localized: "Abmelden"), symbol: "rectangle.portrait.and.arrow.right")],
                head: (AnyView(WideMenuAccounts(rows: rows) { key in
                    state.leave { if key != rows.first(where: \.active)?.key { SwiftlyHaptics.select(); session.switchTo(account: key) } }
                }), CGFloat(rows.count) * WideMenuAccounts.row)) { id in
                state.leave {
                    switch id {
                    case "add": WideSettingsDoor.shared.page = .konto; WideSettingsDoor.shared.deeper = .addAccount; settings()
                    case "out": WideSettingsQuestions.shared.askSignOut()
                    default: settings()
                    }
                }
            }
        }
    }

    /// "Mehr" of a page.
    static func page(_ entries: [WideAction], at anchor: CGRect, edge: WideMenuEdge = .trailing) {
        guard !entries.isEmpty else { return }
        state.open(at: anchor, edge: edge) { _ in
            var rows: [SwiftlyMenuRowSpec] = []
            for (at, entry) in entries.enumerated() {
                if at > 0, entry.group != entries[at - 1].group { rows.append(.divider) }
                rows.append(.action(id: String(at), label: entry.title, symbol: entry.symbol, destructive: entry.destructive))
            }
            return WideMenuLevel(rows: rows) { id in
                guard let at = Int(id), entries.indices.contains(at) else { return }
                state.leave { entries[at].run() }
            }
        }
    }

    /// The order or the library of a list: one of several, the chosen one ticked.
    static func choices(_ choices: [WideChipMenu.Choice], at anchor: CGRect, edge: WideMenuEdge = .leading, choose: @escaping @MainActor (Int) -> Void) {
        state.open(at: anchor, edge: edge, width: WideMetric.menuNarrow) { _ in
            WideMenuLevel(rows: choices.enumerated().map { .check(id: String($0.offset), label: $0.element.label, selected: $0.element.selected) },
                          lit: Set(choices.indices.filter { choices[$0].selected }.map(String.init))) { id in
                guard let at = Int(id), choices.indices.contains(at) else { return }
                state.leave { if !choices[at].selected { choose(at) } }
            }
        }
    }

    /// Several artists in one line: which one?
    static func artists(_ artists: [ArtistRef], at anchor: CGRect, open: @escaping @MainActor (String) -> Void) {
        let known = ArtistPick.reachable(artists)
        if known.count == 1, let id = known[0].id { open(id); return }
        guard known.count > 1 else { return }
        state.open(at: anchor, edge: .leading, width: WideMetric.menuNarrow) { _ in
            WideMenuLevel(rows: known.enumerated().map { .action(id: String($0.offset), label: $0.element.name, symbol: "person") }) { id in
                guard let at = Int(id), known.indices.contains(at), let artist = known[at].id else { return }
                state.leave { open(artist) }
            }
        }
    }

    // MARK: The player

    /// "…" of the player. `extras`: the bar has no room for shuffle and repeat, so they lead the menu. `heart`: nor for the plus.
    static func player(_ now: NowPlayingSource, heart: Bool, extras: Bool, at anchor: CGRect, edge: WideMenuEdge,
                       open: @escaping @MainActor (MusicRoute) -> Void) {
        state.open(at: anchor, edge: edge) { level in
            switch level {
            case Level.sleep: sleep(now)
            case Level.sound: sound()
            default: more(now, heart: heart, extras: extras, open: open)
            }
        }
    }

    private enum Level {
        static let sleep = "sleep", sound = "sound"
    }

    /// What the song in the player offers, in groups; `lit` is on.
    struct PlayerEntries {
        var groups: [[SwiftlyMenuRowSpec]] = []
        var lit: Set<String> = []
        var runs: [String: @MainActor () -> Void] = [:]
    }

    /// The entries themselves, for "…" (iPad) and the right click on the song (Mac).
    static func entries(_ now: NowPlayingSource, heart: Bool, extras: Bool, open: @escaping @MainActor (MusicRoute) -> Void) -> PlayerEntries {
        var groups: [[SwiftlyMenuRowSpec]] = []
        var lit: Set<String> = []
        var runs: [String: @MainActor () -> Void] = [:]
        func row(_ id: String, _ title: String, _ symbol: String, on: Bool = false, _ run: @escaping @MainActor () -> Void) -> SwiftlyMenuRowSpec {
            if on { lit.insert(id) }
            runs[id] = run
            return .action(id: id, label: title, symbol: symbol)
        }

        var left: [SwiftlyMenuRowSpec] = []
        if heart { left.append(row("heart", String(localized: "Lieblingssongs"), now.isFavorite ? "checkmark" : "plus", on: now.isFavorite) { now.toggleFavorite() }) }
        if extras {
            left += [
                row("shuffle", String(localized: "Zufall"), "shuffle", on: now.shuffle) { now.toggleShuffle() },
                row("repeat", String(localized: "Wiederholen"), now.repeatMode == .one ? "repeat.1" : "repeat", on: now.repeatMode != .off) { now.cycleRepeat() },
            ]
        }
        if !left.isEmpty { groups.append(left) }

        var song: [SwiftlyMenuRowSpec] = []
        if !now.id.isEmpty {
            let id = now.id
            song.append(row("playlist", String(localized: "Zu Playlist hinzufügen"), "plus") { AppCore.shared.session.playlistEditModel().openAdd(.songs(ids: [id])) })
        }
        if let mix = now.onSongMix() { song.append(row("mix", String(localized: "Mix zu diesem Song"), "shuffle") { mix() }) }
        if let state = now.download() {
            let load = DownloadAction(state: state, load: now.onDownload, remove: now.onRemoveDownload)
            song.append(row("download", load.label, load.symbol) { load.run() })
        }
        groups.append(song)

        var ways: [SwiftlyMenuRowSpec] = []
        if let album = now.albumId { ways.append(row("album", String(localized: "Zum Album"), "square.stack") { open(.album(id: album)) }) }
        var artists = ArtistPick.reachable(now.artists).compactMap { artist in artist.id.map { (id: $0, name: artist.name) } }
        if artists.isEmpty, let id = now.artistId, !now.artist.isEmpty { artists = [(id: id, name: now.artist)] }
        for artist in artists {
            ways.append(row("artist:" + artist.id, String(localized: "Zu \(artist.name)"), "person") { open(.artist(id: artist.id)) })
        }
        groups.append(ways)
        return PlayerEntries(groups: groups.filter { !$0.isEmpty }, lit: lit, runs: runs)
    }

    private static func more(_ now: NowPlayingSource, heart: Bool, extras: Bool, open: @escaping @MainActor (MusicRoute) -> Void) -> WideMenuLevel {
        let entries = entries(now, heart: heart, extras: extras, open: open)
        var groups = entries.groups
        let lit = entries.lit, runs = entries.runs

        var levels: [SwiftlyMenuRowSpec] = []
        if let menu = now.sleepMenu() {
            levels.append(.value(id: Level.sleep, label: String(localized: "Einschlaf-Timer"), value: SleepWords.value(now, menu)))
        }
        let settings = AppCore.shared.session.settings
        levels.append(.value(id: Level.sound, label: String(localized: "Equalizer"), value: EqualizerScreen.presetName(settings.part.eqPreset)))
        groups.append(levels)

        let rows = groups.filter { !$0.isEmpty }.enumerated().flatMap { at, group in (at == 0 ? [] : [SwiftlyMenuRowSpec.divider]) + group }
        return WideMenuLevel(rows: rows, lit: lit, symbols: [Level.sleep: "moon", Level.sound: "slider.horizontal.3"],
                             counts: now.sleep.endsAt != nil) { id in
            if id == Level.sleep || id == Level.sound { state.navigator.push(id); return }
            // Heart, shuffle and repeat only change their colour: the menu stays.
            if ["heart", "shuffle", "repeat"].contains(id) { SwiftlyHaptics.tap(.light); runs[id]?(); return }
            state.leave { runs[id]?() }
        }
    }

    private static func sleep(_ now: NowPlayingSource) -> WideMenuLevel {
        let _ = now.sleep   // the chosen option follows the core's part
        let options = now.sleepMenu()?.options ?? []
        let rows = options.enumerated().map { at, option in
            SwiftlyMenuRowSpec.check(id: String(at), label: option.label, detail: option.selected ? SleepWords.left(now) : nil, selected: option.selected)
        }
        return WideMenuLevel(title: String(localized: "Einschlaf-Timer"), rows: rows, lit: Set(options.indices.filter { options[$0].selected }.map(String.init)),
                             counts: now.sleep.endsAt != nil) { id in
            guard let at = Int(id), options.indices.contains(at) else { return }
            if !options[at].selected { SwiftlyHaptics.select() }
            state.leave { now.onSleep(options[at].choice) }
        }
    }

    /// The presets of the equalizer; its bands are in the settings.
    private static func sound() -> WideMenuLevel {
        let settings = AppCore.shared.session.settings
        let presets = settings.eqPresets, chosen = settings.part.eqPreset
        let rows = presets.enumerated().map { at, preset in
            SwiftlyMenuRowSpec.check(id: String(at), label: EqualizerScreen.presetName(preset), selected: preset == chosen)
        }
        return WideMenuLevel(title: String(localized: "Equalizer"), rows: rows,
                             lit: Set(presets.indices.filter { presets[$0] == chosen }.map(String.init))) { id in
            guard let at = Int(id), presets.indices.contains(at), presets[at] != chosen else { return }
            SwiftlyHaptics.select()
            settings.setEqPreset(presets[at])   // the menu stays: presets are compared by ear
        }
    }

    // MARK: Devices

    /// "Abspielen auf": this device, the speakers, the other players; on the iPad the system's own list as well.
    static func devices(at anchor: CGRect) {
        let session = AppCore.shared.session, sheet = AppCore.shared.deviceSheet
        guard let connect = session.connect else { return }
        let model = DeviceListModel(connect: connect, session: session, thisGlyph: WideMetric.desktop ? "laptopcomputer" : "ipad",
                                    thisTitle: WideMetric.desktop ? String(localized: "Dieser Mac") : String(localized: "Dieses iPad"),
                                    close: { state.close() })
        state.open(at: anchor, width: WideMetric.menuDevices) { _ in
            let listed = model.listed
            let rows = listed.map { row in
                SwiftlyMenuRowSpec.device(id: row.id, name: row.entry.title, kind: row.kind ?? row.entry.sub ?? "", loading: row.entry.busy,
                                          enabled: row.entry.tappable, symbol: row.entry.icon)
            }
            return WideMenuLevel(rows: [.section(model.title)] + rows, lit: Set(listed.filter(\.entry.active).map(\.id)),
                                 foot: AnyView(WideDeviceFoot(model: model, volume: listed.contains { $0.entry.showsVolume }))) { id in
                guard let row = listed.first(where: { $0.id == id }) else { return }
                if !row.entry.active { SwiftlyHaptics.select() }
                row.entry.perform()
            }
        } closed: {
            connect.setSheetOpen(false)
            sheet.inMenu = false
        }
        connect.setSheetOpen(true)
        sheet.inMenu = true
    }
}

/// Under the devices: what the search has to say, the system's own list, and the volume of the speaker that plays.
private struct WideDeviceFoot: View {
    let model: DeviceListModel
    let volume: Bool

    private static let airPlay = "airplay"

    var body: some View {
        VStack(spacing: 0) {
            if case .searching(spinner: true) = model.phase {
                HStack(spacing: SwiftlyTokens.Spacing.sm) {
                    LoadingSpinner()
                    words(Text("Sucht weitere Geräte …"))
                }
                .padding(.horizontal, SwiftlyMenuMetric.pad)
                .frame(minHeight: SwiftlyMenuMetric.row)
            } else if let note = model.note {
                HStack(spacing: SwiftlyTokens.Spacing.sm) {
                    words(Text(note))
                    if model.canRetry {
                        Button { model.retry() } label: {
                            Text("Erneut versuchen")
                                .growing(Theme.listTitleStep)
                                .foregroundStyle(SwiftlyTokens.Colors.textOnGlass.color)
                                .frame(minHeight: SwiftlyMenuMetric.row)
                                .contentShape(Rectangle())
                        }
                        .buttonStyle(Theme.PressButton())
                    }
                }
                .padding(.horizontal, SwiftlyMenuMetric.pad)
                .frame(minHeight: SwiftlyMenuMetric.row)
            }
            if !WideMetric.desktop { systemList }
            if volume, let connect = AppCore.shared.session.connect {
                SwiftlyHairline().padding(.horizontal, SwiftlyMenuMetric.pad)
                SonosVolumeSlider(connect: connect, height: SwiftlyMenuMetric.row, fill: SwiftlyTokens.Colors.textOnGlass.color)
                    .padding(.horizontal, SwiftlyMenuMetric.pad)
            }
        }
        .task(id: AppCore.shared.session.online) { await model.waitForAnswer() }
        .onChange(of: model.connect.output.state) { old, new in model.follow(from: old, to: new) }
    }

    private func words(_ text: Text) -> some View {
        text.growing(Theme.captionDefaultStep)
            .foregroundStyle(SwiftlyTokens.Colors.textOnGlass.color)
            .frame(maxWidth: .infinity, alignment: .leading)
    }

    /// The system's route picker lies unseen over the row: only it can open the list of speakers and headphones.
    private var systemList: some View {
        SwiftlyMenuLevelView(spec: SwiftlyMenuLevelSpec(id: Self.airPlay, rows: [
            .device(id: Self.airPlay, name: String(localized: "AirPlay und Bluetooth"), kind: "", symbol: "airplayvideo"),
        ])) { _ in }
            .environment(\.swiftlyMenuLevelID, Self.airPlay)   // the arrow keys belong to the level above
            .overlay { AirPlayRoutePicker(tint: .clear, activeTint: .clear) }
            .accessibilityElement(children: .combine)
            .accessibilityAddTraits(.isButton)
    }
}

/// **The device button** of the floating player and the big one: the AirPlay glyph, in the accent while another device plays. With
/// room (`named`) the device's name stands in the glyph's place.
struct WideDeviceButton: View {
    let now: NowPlayingSource
    var named = false
    /// The iPad's big player: the name of another device stands small under the glyph, as on the phone.
    var under = false
    @State private var place = WideMenuPlace()
    @Environment(\.wideMenuOver) private var over
    @Environment(\.swiftlyGlobalScale) private var scale

    var body: some View {
        Group { if under { stacked } else { plain } }
            .accessibilityIdentifier("player-device")
            .wideMenuPlace(place)
    }

    private var stacked: some View {
        WideBarButton(symbol: glyph, label: label, glyph: Self.big, on: now.device != nil, action: open)
            .overlay(alignment: .top) {
                if let device = now.device {
                    // From the glyph's own edge inwards, so a long name stays on the screen.
                    Text(verbatim: device.label)
                        .growing(12, .medium)   // token-lint: allow template: name of the device that plays
                        .foregroundStyle(Theme.accent)
                        .lineLimit(1)
                        .frame(width: Self.barName, alignment: .trailing)
                        .frame(width: SwiftlyTokens.Size.playerGlass, alignment: .trailing)
                        .offset(y: SwiftlyTokens.Size.playerGlass)
                        .allowsHitTesting(false)
                        .accessibilityHidden(true)
                        .transition(.opacity)
                }
            }
            .animation(SwiftlyMotion.animation(.toggle, reduceMotion: Theme.motionReduced), value: now.device?.label)
    }

    private var glyph: String { now.device?.icon ?? (WideMetric.desktop ? "display" : "ipad") }
    private var label: Text { now.device.map { Text("\($0.label), Abspielen auf") } ?? Text("Abspielen auf") }
    private static let big: CGFloat = 22   // token-lint: allow template: bare glyphs, as on the phone

    /// The bar: the glyph, and with room the name, in the accent while the music plays elsewhere.
    private var plain: some View {
        Button(action: open) {
            HStack(spacing: SwiftlyTokens.Spacing.sm) {
                Image(icon: glyph, size: WideBarMetric.right).font(.app(size: WideBarMetric.right))
                // The iPad names only another device.
                if named, let name = now.device?.label ?? (WideMetric.desktop ? "Mac" : nil) {
                    Text(verbatim: name)
                        .growing(Theme.captionDefaultStep.size, .semibold)
                        .lineLimit(1)
                        .truncationMode(.tail)
                        .frame(maxWidth: Self.barName, alignment: .leading)
                        .fixedSize()
                }
            }
            .foregroundStyle(now.device == nil ? PlayerInk.quiet : Theme.accent)
            .padding(.horizontal, SwiftlyTokens.Spacing.sm)
            .frame(height: SwiftlyTokens.Size.playerGlass)
            .contentShape(Rectangle())
        }
        .buttonStyle(Theme.PressButton())
        .accessibilityLabel(label)
        .modifier(WideTip(text: Text("Abspielen auf")))
    }
    private static let barName: CGFloat = 140   // token-lint: allow template: longest name of a device in the bar

    private func open() { WideMenus.devices(at: over.anchor(place.frame, scale: scale)) }
}

/// The accounts of this device in the profile's menu: picture, name, server; the one in use has the tick.
private struct WideMenuAccounts: View {
    let rows: [AccountRow]
    let pick: (String) -> Void
    static let row: CGFloat = 56   // token-lint: allow template: account in the menu

    var body: some View {
        VStack(spacing: 0) { ForEach(rows, id: \.key) { WideMenuAccount(row: $0, pick: pick) } }
    }
}

private struct WideMenuAccount: View {
    let row: AccountRow
    let pick: (String) -> Void
    @State private var hovers = false

    var body: some View {
        Button { pick(row.key) } label: {
            HStack(spacing: SwiftlyTokens.Spacing.md) {
                WideProfilePicture(name: row.userName, address: row.imageUrl.flatMap(URL.init(string:)), stored: nil, side: SwiftlyTokens.Size.playerGlass)
                VStack(alignment: .leading, spacing: 2) {   // token-lint: allow title to line, as a song row
                    Text(verbatim: row.userName).growing(Theme.listTitleStep).foregroundStyle(Theme.font)
                    Text(verbatim: "\(row.service.brandName) \u{B7} \(row.serverName)").growing(Theme.captionDefaultStep).foregroundStyle(Theme.fontQuiet)
                }
                .lineLimit(1)
                .frame(maxWidth: .infinity, alignment: .leading)
                if row.active {
                    Image(icon: "checkmark", size: Theme.rowSymbolSize).font(.app(size: Theme.rowSymbolSize)).foregroundStyle(Theme.accent).accessibilityHidden(true)
                }
            }
            .padding(.horizontal, SwiftlyTokens.Spacing.sm)
            .frame(height: WideMenuAccounts.row)
            .background(SwiftlyTokens.Colors.surfaceHover.color.opacity(hovers ? 1 : 0), in: RoundedRectangle(cornerRadius: SwiftlyCorner.menuRow, style: .continuous))
            .contentShape(Rectangle())
        }
        .buttonStyle(Theme.PressButton(.wide))
        .modifier(WideHover(on: $hovers))
        .accessibilityElement(children: .combine)
        .accessibilityAddTraits(row.active ? .isSelected : [])
    }
}
