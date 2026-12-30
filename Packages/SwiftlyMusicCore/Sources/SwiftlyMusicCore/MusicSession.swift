import Foundation
import Network
import Observation

/// **The one object a Music app holds.** It owns the `MusicCore`, the models that live as long as the
/// app (`signIn`, `start`) and the host loops the core asks for:
///
///  - the core's change counter: when the accounts part rings, `accounts` is re-read, the Start page
///    loads for the new active account and the player (if any) restores that account's queue;
///  - the network path: `StartIntent.setOnline` and `PlayerIntent.networkChanged`;
///  - once at launch, after the player exists and an account is signed in: `PlayerIntent.restore`.
///
/// Run `run()` from a long-lived `.task`. Screens get their models from here (`albumModel`) and never
/// build view models themselves.
@MainActor
@Observable
public final class MusicSession {
    public let core: MusicCore
    public let signIn: SignInModel
    public let start: StartModel
    /// The accounts, active one first marked `active`; empty means "show sign-in".
    public private(set) var accounts: AccountsPart
    /// The player model, once `makePlayer(sink:)` ran.
    public private(set) var player: PlayerModel?
    /// Bibliothek and Suche: made once, they live as long as the app (the places keep their state). **Made while a page draws,
    /// so nothing watches these two**: SwiftUI can end the app when a watched value changes in the middle of an update.
    /// A page reads them through `libraryModel()` and `searchModel()`.
    @ObservationIgnored private(set) var library: LibraryModel?
    @ObservationIgnored private(set) var search: SearchModel?
    @ObservationIgnored private var playlistEdit: PlaylistEditModel?
    @ObservationIgnored private var audiobooks: AudiobooksModel?
    @ObservationIgnored private var collectionPlay: CollectionPlayModel?
    /// "Abspielen auf": the other devices and the mirrored player (made with the player).
    public private(set) var connect: ConnectModel?
    /// The settings the core keeps (quality, loudness, lyrics, plays reported, colour from the cover, Wi-Fi only).
    public let settings: MusicSettingsModel
    /// Smart Downloads: the page and the one transfer host of the downloads (its loop runs in `run()`).
    public let smartDownloads: SmartDownloadsModel
    /// Asking a Swiftly Engine for music the library lacks: invisible on every other server (`requests.isOn`).
    public let requests: RequestsModel
    /// Whether the network path is satisfied (the sheet says "offline" instead of searching).
    public private(set) var online = true
    /// The stored accounts could not be read: iOS started the app before the first unlock after a restart. Nobody knows yet
    /// whether somebody is signed in, so no page may ask for a server; `run()` reads them as soon as the device allows it.
    public private(set) var accountsUnreadable = false
    /// The stored accounts came only after the launch, once the device was unlocked. Stays false when somebody signed in by hand
    /// meanwhile. Set before `accountsUnreadable` falls, so whoever watches that one can ask this one.
    public private(set) var accountsCameLate = false

    /// The user's own headers changed: a picture loader outside the core reads `ownHeadersTable()` again.
    @ObservationIgnored public var onOwnHeaders: (() -> Void)?

    @ObservationIgnored private let locale: String
    @ObservationIgnored private var seen: UInt64
    @ObservationIgnored private var activeKey: String?

    /// - Parameters:
    ///   - locale: the language code the core words its texts in (`"de"`, `"en"`).
    ///   - log: the core's log lines (and this session's); they never contain secrets.
    public init(
        secrets: SecretStore, store: KeyValueStore, http: HttpClient, installId: String, appVersion: String,
        deviceName: String = ProcessInfo.processInfo.hostName, supportBase: URL? = nil,
        locale: String = Locale.current.language.languageCode?.identifier ?? "en",
        log: @escaping @Sendable (String) -> Void = { _ in }
    ) throws {
        let platform = MusicPlatformHost(deviceName: deviceName, supportBase: supportBase, log: log)
        let core = try MusicCore(
            platform: platform, secrets: secrets, store: store, http: http, installId: installId,
            appVersion: appVersion)
        self.core = core
        self.locale = locale
        self.seen = core.version()
        self.accounts = core.accounts()
        self.accountsUnreadable = core.accountsUnreadable()
        self.signIn = SignInModel(vm: core.signInVm(locale: locale))
        self.start = StartModel(vm: core.startVm(locale: locale))
        self.settings = MusicSettingsModel(vm: core.settingsVm())
        self.smartDownloads = SmartDownloadsModel(
            vm: core.smartDownloadsVm(locale: locale), root: URL(fileURLWithPath: platform.dataDir(), isDirectory: true))
        let requests = RequestsModel(vm: core.requestsVm(locale: locale))
        self.requests = requests
        self.activeKey = accounts.rows.first(where: \.active)?.key
        start.setOutsideNewReleases(requests)
        requests.onAvailability = { [start] in start.outsideChanged() }
        requests.onLibraryChange = { [weak self] in
            self?.start.refresh()
            self?.library?.refresh()
        }
        // The stored rails before the first frame (the launch builds them once, behind the launch screen).
        if isSignedIn { start.load() }
        log("music-core: started, \(accounts.rows.count) account(s), start status \(start.status)")
    }

    /// Whether an account is signed in.
    public var isSignedIn: Bool { accounts.rows.contains(where: \.active) }

    /// The server refuses the stored sign-in of the active account: the app says so and offers the sign-in; the
    /// account, its queue and its downloads stay.
    public var signInExpired: Bool { accounts.rows.first(where: \.active)?.expired ?? false }

    /// The player model (made once). The core decodes and streams the audio itself; `sink` is the host's PCM
    /// output. Sends `restore` when an account is signed in.
    @discardableResult
    public func makePlayer(sink: PcmSink) throws -> PlayerModel {
        if let player { return player }
        let model = PlayerModel(vm: try core.playerVm(sink: sink, stream: URLSessionStreamHost()))
        model.vm.setLocale(locale: locale)
        model.onFavouritesChanged = { [smartDownloads] in smartDownloads.refreshSoon() }
        player = model
        let socket = URLSessionConnectSocket()
        let connectVm = try core.connectVm(player: model.vm, socket: socket)
        socket.bind(connectVm)
        connect = ConnectModel(vm: connectVm, socket: socket)
        if isSignedIn {
            model.restore()
            connect?.start()
            requests.check()
        }
        return model
    }

    /// A model for one album page. Run its `observe()` and call `load()` from the screen.
    public func albumModel(albumId: String) -> AlbumModel {
        guard let player else { preconditionFailure("makePlayer(sink:) comes before the first album page") }
        let vm = core.albumVm(locale: locale, albumId: albumId, player: player.vm)
        let model = AlbumModel(vm: vm, player: player.vm)
        model.onFavouritesChanged = { [smartDownloads] in smartDownloads.refreshSoon() }
        return model
    }

    /// A playlist page (`playlistId`), or Lieblingssongs when it is nil.
    public func playlistModel(playlistId: String?) -> TrackListModel {
        guard let player else { preconditionFailure("makePlayer(sink:) comes before a playlist page") }
        let model = TrackListModel(playlist: core.playlistVm(locale: locale, playlistId: playlistId, player: player.vm), player: player.vm)
        model.onFavouritesChanged = { [smartDownloads] in smartDownloads.refreshSoon() }
        return model
    }

    /// An instant mix for an artist or a genre.
    public func mixModel(target: MixSuggestionTarget) -> TrackListModel {
        guard let player else { preconditionFailure("makePlayer(sink:) comes before a mix page") }
        let model = TrackListModel(mix: core.mixVm(locale: locale, target: target, player: player.vm), player: player.vm)
        model.onFavouritesChanged = { [smartDownloads] in smartDownloads.refreshSoon() }
        return model
    }

    public func artistModel(artistId: String) -> ArtistModel {
        guard let player else { preconditionFailure("makePlayer(sink:) comes before an artist page") }
        let model = ArtistModel(vm: core.artistVm(locale: locale, artistId: artistId, player: player.vm), player: player.vm)
        model.onFavouritesChanged = { [smartDownloads] in smartDownloads.refreshSoon() }
        model.setMissingReleases(requests)
        return model
    }

    public func genreModel(genre: String) -> GenreModel {
        guard let player else { preconditionFailure("makePlayer(sink:) comes before a genre page") }
        return GenreModel(vm: core.genreVm(locale: locale, genre: genre, player: player.vm))
    }

    /// Geladen: what is kept on this device.
    public func downloadedModel() -> DownloadedModel {
        DownloadedModel(vm: core.downloadedVm(locale: locale))
    }

    /// "Alle" next to Top-Songs of an artist: up to 50 songs in one list.
    public func artistTopModel(artistId: String, name: String) -> TrackListModel {
        guard let player else { preconditionFailure("makePlayer(sink:) comes before an artist's song list") }
        return TrackListModel(playlist: core.artistTopVm(locale: locale, artistId: artistId, artistName: name, player: player.vm), player: player.vm)
    }

    /// "Alle" next to Alben of an artist: its albums without singles, newest first.
    public func artistAlbumsListModel(artistId: String) -> RailListModel {
        RailListModel(vm: core.artistAlbumsVm(locale: locale, artistId: artistId))
    }

    /// **"Verbindung prüfen"**: one timed round trip to the active account's server, through the core
    /// (`MusicCore.checkConnection`). Without network the core is not asked: the answer is `unreachable` at once.
    public func checkConnection() async -> ConnectionCheck {
        guard online else { return .unreachable }
        do {
            let result = try await core.checkConnection()
            print("[music-core] connection check: \(result)")
            return result
        } catch {
            print("[music-core] connection check failed: \(error)")
            return .error(text: "\(error)")
        }
    }

    /// Quick Connect under Konto: this account approves another device by its code.
    public func deviceApprovalModel() -> DeviceApprovalModel {
        DeviceApprovalModel(vm: core.deviceApprovalVm(locale: locale))
    }

    /// The Hörbücher page: the books and their parts, on the core's browse tree (made once, after `makePlayer`).
    public func audiobooksModel() -> AudiobooksModel {
        if let audiobooks { return audiobooks }
        guard let player else { preconditionFailure("makePlayer(sink:) comes before the Hörbücher") }
        let model = AudiobooksModel(vm: core.autoBrowseVm(locale: locale, player: player.vm))
        model.setOnline(online)
        audiobooks = model
        return model
    }

    /// The whole list behind "Alle ›" of a Start rail.
    public func railListModel(kind: RailKind) -> RailListModel {
        RailListModel(vm: core.railListVm(locale: locale, kind: kind))
    }

    /// The Bibliothek model (made once, after `makePlayer`). The screen runs its `observe()` and sends `load()`.
    public func libraryModel() -> LibraryModel {
        if let library { return library }
        guard let player else { preconditionFailure("makePlayer(sink:) comes before the Bibliothek") }
        let model = LibraryModel(vm: core.libraryVm(locale: locale, player: player.vm))
        model.onFavouritesChanged = { [smartDownloads] in smartDownloads.refreshSoon() }
        model.setOnline(online)
        library = model
        return model
    }

    /// The playlist editing sheet and notes (made once; the host view runs its `observe()`).
    public func playlistEditModel() -> PlaylistEditModel {
        if let playlistEdit { return playlistEdit }
        let model = PlaylistEditModel(vm: core.playlistEditVm(locale: locale))
        playlistEdit = model
        return model
    }

    /// Playing and loading an album, a playlist or an artist from its tile (made once, after `makePlayer`).
    public func collectionPlayModel() -> CollectionPlayModel {
        if let collectionPlay { return collectionPlay }
        guard let player else { preconditionFailure("makePlayer(sink:) comes before the menu of a tile") }
        let model = CollectionPlayModel(vm: core.collectionVm(locale: locale, player: player.vm))
        model.onNotice = { [weak self] in self?.playlistEditModel().show($0) }
        model.onPlayed = { [weak self] in self?.recentChanged() }
        collectionPlay = model
        return model
    }

    /// The Suche model (made once, after `makePlayer`).
    public func searchModel() -> SearchModel {
        if let search { return search }
        guard let player else { preconditionFailure("makePlayer(sink:) comes before the Suche") }
        let model = SearchModel(vm: core.searchVm(locale: locale, player: player.vm))
        model.onFavouritesChanged = { [smartDownloads] in smartDownloads.refreshSoon() }
        model.setOutsideSearch(requests)
        model.setOnline(online)
        search = model
        return model
    }

    /// Something was played: the rails of Start and the recently-played order of Bibliothek re-read it.
    /// The core calls read sqlite, so they leave the main thread (tapping Abspielen stuttered while they ran inside the
    /// tap's frame); one chain keeps two quick plays in order, so the second re-read always lands after the first.
    public func recentChanged() {
        smartDownloads.refreshSoon()
        let start = start, library = library, previous = recentChain
        recentChain = Task {
            await previous?.value
            await start.recentChanged()
            await library?.recentChanged()
        }
    }
    @ObservationIgnored private var recentChain: Task<Void, Never>?

    /// The tint feeder for a cover that was just decoded (`CoverPixels.decode`): `url` is the tile's `tintKey`.
    @discardableResult
    public func coverSeen(url: String, decoded: CoverPixels.Decoded) -> CoverTint? {
        core.coverSeen(url: url, rgba: decoded.rgba, width: UInt32(clamping: decoded.width), height: UInt32(clamping: decoded.height))
    }

    /// The scene came to the front or went to the background (Connect polls only in front; Navidrome saves the queue).
    public func sceneChanged(front: Bool) {
        connect?.foreground(front)
        requests.foreground(front)
        if isSignedIn, front { requests.check() }
        smartDownloads.background(!front)
        if !front { connect?.saveQueue() } else if isSignedIn { smartDownloads.foreground() }
        // Asked anew: somebody may have signed in a moment ago.
        else if !accountsUnreadable, !core.accounts().rows.contains(where: \.active) { smartDownloads.nobodySignedIn() }
    }

    public func switchTo(account key: String) { core.switchTo(key: key) }
    public func signOut(account key: String) { core.signOut(key: key) }

    /// The user's own headers of an account's server (secrets: never log them).
    public func ownHeaders(account key: String) -> [OwnHeader] { core.ownHeaders(key: key) }
    public func setOwnHeaders(_ headers: [OwnHeader], account key: String) { core.setOwnHeaders(key: key, headers: headers) }

    /// The host loops; returns when the calling Task is cancelled.
    public func run() async {
        if isSignedIn { smartDownloads.refresh() }   // the Start load ran in `init`
        async let accountLoop: Void = watchAccounts()
        async let storedLoop: Void = readStoredAccounts()
        async let networkLoop: Void = watchNetwork()
        async let startLoop: Void = start.observe()
        async let signInLoop: Void = signIn.observe()
        async let settingsLoop: Void = settings.observe()
        async let connectLoop: Void = connect?.observe() ?? ()
        async let requestsLoop: Void = requests.observe()
        async let smartLoop: Void = smartDownloads.observe()
        _ = await (accountLoop, storedLoop, networkLoop, startLoop, signInLoop, settingsLoop, connectLoop, requestsLoop, smartLoop)
    }

    /// After a launch before the first unlock: asks until the store answers (or somebody signed in). The core rings the accounts
    /// part then, so player, Start and downloads follow in `watchAccounts` as after a sign-in.
    private func readStoredAccounts() async {
        while accountsUnreadable {
            readStoredAccountsNow()
            guard accountsUnreadable else { return }
            do { try await Task.sleep(for: .milliseconds(300)) } catch { return }
        }
    }

    /// One attempt; also behind "Erneut versuchen".
    public func readStoredAccountsNow() {
        guard accountsUnreadable else { return }
        let nobodySignedIn = core.accountsUnreadable()   // a sign-in by hand ends it in the core first
        _ = core.rereadAccounts()
        guard !core.accountsUnreadable() else { return }
        accountsCameLate = nobodySignedIn
        accounts = core.accounts()   // first: the sign-in must not flash up between the two
        accountsUnreadable = false
    }

    private func watchAccounts() async {
        let accountsBit = partAccounts(), headersBit = partOwnHeaders()
        await observeChanges(from: seen, changed: { [core] seen in try await core.changed(seen: seen) }) { change in
            if change.parts & headersBit != 0 { onOwnHeaders?() }
            guard change.parts & accountsBit != 0 else { return }
            let wasExpired = signInExpired
            accounts = core.accounts()
            let key = accounts.rows.first(where: \.active)?.key
            guard key != activeKey else {
                if wasExpired, !signInExpired { signedInAgain() }
                return
            }
            activeKey = key
            player?.accountChanged()
            connect?.stop()
            settings.reload()
            smartDownloads.accountChanged()
            requests.check()
            if key != nil {
                audiobooks?.reset()
                connect?.start()
                start.load()
                library?.load()
                search?.load()
            } else {
                smartDownloads.nobodySignedIn()
                signIn.reset()   // the core's sign-in flow stays "signed in" after the last account goes
            }
        }
    }

    /// The same account holds a sign-in the server takes again: everything that lives as long as the app asks anew.
    private func signedInAgain() {
        player?.accountChanged()
        smartDownloads.accountChanged()
        audiobooks?.reset()
        requests.check()
        start.load()
        library?.load()
        search?.load()
    }

    private func watchNetwork() async {
        let monitor = NWPathMonitor()
        let paths = AsyncStream<NWPath> { continuation in
            monitor.pathUpdateHandler = { continuation.yield($0) }
            continuation.onTermination = { _ in monitor.cancel() }
            monitor.start(queue: DispatchQueue(label: "de.paulherter.swiftly.music.network"))
        }
        var last: Bool?
        for await path in paths {
            let online = path.status == .satisfied
            self.online = online
            if online != last {
                last = online
                start.setOnline(online)
                library?.setOnline(online)
                search?.setOnline(online)
                audiobooks?.setOnline(online)
            }
            let connection: Connection =
                switch NetworkLine(path) {
                case .none: .none
                case .wifi: .wifi
                case .cellular: .cellular
                }
            player?.networkChanged(connection)
            smartDownloads.networkChanged(connection)
        }
    }
}
