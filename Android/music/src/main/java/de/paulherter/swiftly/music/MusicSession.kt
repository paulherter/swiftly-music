package de.paulherter.swiftly.music

import android.app.PendingIntent
import android.content.Context
import android.content.Intent
import android.graphics.Bitmap
import android.net.ConnectivityManager
import android.net.Network
import android.net.NetworkCapabilities
import android.os.SystemClock
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshotFlow
import de.paulherter.swiftly.music.audio.CoreSink
import de.paulherter.swiftly.music.audio.MusicAudioSink
import de.paulherter.swiftly.music.audio.MusicPlaybackHost
import de.paulherter.swiftly.music.audio.PlaybackTexts
import de.paulherter.swiftly.music.core.AccountRow
import de.paulherter.swiftly.music.core.AlbumIntent
import de.paulherter.swiftly.music.core.AlbumView
import de.paulherter.swiftly.music.core.AlbumVm
import de.paulherter.swiftly.music.core.CollectionIntent
import de.paulherter.swiftly.music.core.CollectionView
import de.paulherter.swiftly.music.core.ConnectIntent
import de.paulherter.swiftly.music.core.ConnectNotice
import de.paulherter.swiftly.music.core.Connection
import de.paulherter.swiftly.music.core.CoverTint
import de.paulherter.swiftly.music.core.EqPreset
import de.paulherter.swiftly.music.core.LibraryIntent
import de.paulherter.swiftly.music.core.LibrarySort
import de.paulherter.swiftly.music.core.LibraryView
import de.paulherter.swiftly.music.core.LyricsPart
import de.paulherter.swiftly.music.core.MusicCore
import de.paulherter.swiftly.music.core.MusicSettingsIntent
import de.paulherter.swiftly.music.core.MusicSettingsPart
import de.paulherter.swiftly.music.core.MusicWords
import de.paulherter.swiftly.music.core.NowPart
import de.paulherter.swiftly.music.core.OutputTarget
import de.paulherter.swiftly.music.core.PlayerIntent
import de.paulherter.swiftly.music.core.PlayerVm
import de.paulherter.swiftly.music.core.PlaylistEditIntent
import de.paulherter.swiftly.music.core.PlaylistEditView
import de.paulherter.swiftly.music.core.QueuePart
import de.paulherter.swiftly.music.core.RailsPart
import de.paulherter.swiftly.music.core.RequestsAvailability
import de.paulherter.swiftly.music.core.RequestsIntent
import de.paulherter.swiftly.music.core.RequestsPart
import de.paulherter.swiftly.music.core.SearchIntent
import de.paulherter.swiftly.music.core.SearchView
import de.paulherter.swiftly.music.core.SignInIntent
import de.paulherter.swiftly.music.core.SignInView
import de.paulherter.swiftly.music.core.SleepMenu
import de.paulherter.swiftly.music.core.SleepPart
import de.paulherter.swiftly.music.core.SmartDownloadsIntent
import de.paulherter.swiftly.music.core.SmartDownloadsView
import de.paulherter.swiftly.music.core.StartIntent
import de.paulherter.swiftly.music.core.StartStatus
import de.paulherter.swiftly.music.core.partAccounts
import de.paulherter.swiftly.music.core.partPlayerLyrics
import de.paulherter.swiftly.music.core.partPlayerNow
import de.paulherter.swiftly.music.core.partPlayerQueue
import de.paulherter.swiftly.music.core.partPlayerSleep
import de.paulherter.swiftly.music.core.partStartRails
import de.paulherter.swiftly.music.core.partStartStatus
import de.paulherter.swiftly.music.host.AndroidHttpClient
import de.paulherter.swiftly.music.host.AndroidKeyValueStore
import de.paulherter.swiftly.music.host.AndroidSecretStore
import de.paulherter.swiftly.music.tv.TvActivity
import de.paulherter.swiftly.music.tv.isTv
import de.paulherter.swiftly.shared.Texts
import de.paulherter.swiftly.shared.translated
import java.io.File
import java.util.UUID
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.drop
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

/**
 * **The running app without a window** (iOS `AppCore`): the core, its view models, the sound and the system controls. The pages read
 * the parts below and send intents; everything they show was decided by the core. Main thread only.
 */
class MusicSession(context: Context) {
    internal val app = context.applicationContext
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.Main.immediate)
    internal val locale = Texts.language

    val core = MusicCore(
        platform = AndroidMusicPlatform(app),
        secrets = AndroidSecretStore.of(app),
        store = AndroidKeyValueStore.of(app),
        http = AndroidHttpClient(),
        installId = installId(app),
        appVersion = BuildConfig.VERSION_NAME,
    )
    private val signInVm = core.signInVm(locale)
    private val startVm = core.startVm(locale)
    val player: PlayerVm = core.playerVm(CoreSink(MusicAudioSink(app, muted = MusicProof.muted)), AndroidStreamHttp())
    val covers = Covers(app)
    private val supportModel = core.supportModel()
    val looks = Looks(core.lookModel(), own = { supportModel.status().supporter })
    private val madeUp = BuildConfig.DEBUG && MusicProof["MusicProofSupport"] != null
    val support = Support(supportModel, looks, byCode = Way.BY_CODE && Share.BUILT && !madeUp) { buyer -> if (madeUp) MadeUpStore(buyer) else storeChannel(app, buyer) }
    /** One support on all of a person's own devices; empty unless the build has it. */
    val share = Share(this).also { support.onAnswered = it::storeAnswered }
    internal val iconMoment = IconSwitchMoment()

    /** A cover's colour: what the core remembers, else out of the picture. */
    suspend fun tint(cover: GlowCover): CoverTint? {
        off { core.tint(cover.key) }?.let { return it }
        val picture = cover.url?.let { covers.bitmap(it) } ?: return null
        return off { picture.rgba().let { core.coverSeen(cover.key, it.bytes, it.width.toUInt(), it.height.toUInt()) } }
    }


    private val libraryVm = core.libraryVm(locale, player)
    private val searchVm = core.searchVm(locale, player)
    private val editVm = core.playlistEditVm(locale)
    private val collectionVm = core.collectionVm(locale, player)
    private val settingsVm = core.settingsVm()
    internal val requestsVm = core.requestsVm(locale)
    private val smartVm = core.smartDownloadsVm(locale)
    private val socket = AndroidConnectSocket()
    private val connectVm = core.connectVm(player, socket).also { socket.vm = it }

    // What the whole app shares; the session keeps them current, the pages only read them.
    val library: PageModel<LibraryView, LibraryIntent> = PageModel(libraryVm::view, libraryVm::send, libraryVm::changed)
    val search: PageModel<SearchView, SearchIntent> = PageModel(searchVm::view, searchVm::send, searchVm::changed)
    val edit: PageModel<PlaylistEditView, PlaylistEditIntent> = PageModel(editVm::view, editVm::send, editVm::changed)
    val collection: PageModel<CollectionView, CollectionIntent> = PageModel(collectionVm::view, collectionVm::send, collectionVm::changed)
    val requests: PageModel<RequestsPart, RequestsIntent> = PageModel(
        { RequestsProof.part ?: requestsVm.part() }, { if (RequestsProof.scene == null) requestsVm.send(it) }, requestsVm::changed)
    val connect = ConnectModel(connectVm)
    var settings: MusicSettingsPart by mutableStateOf(settingsVm.part())
        private set
    var smart: SmartDownloadsView by mutableStateOf(smartVm.view())
        private set
    val downloads = DownloadHost(app, smartVm, scope, File(AndroidMusicPlatform(app).dataDir()))

    private val speakers = SonosDiscovery(app, connect, scope)

    private val host = MusicPlaybackHost(app, ConnectPlayer(this), words(), openPlayer(app))

    var accounts: List<AccountRow> by mutableStateOf(core.accounts().rows)
        private set
    var signIn: SignInView by mutableStateOf(signInVm.view())
        private set
    var rails: RailsPart by mutableStateOf(startVm.rails())
        private set
    var startStatus: StartStatus by mutableStateOf(startVm.status())
        private set
    var now: NowPart by mutableStateOf(player.now())
        private set
    var queue: QueuePart by mutableStateOf(player.queue())
        private set
    var sleep: SleepPart by mutableStateOf(player.sleep())
        private set
    var lyrics: LyricsPart by mutableStateOf(player.lyrics())
        private set

    val active: AccountRow? get() = accounts.firstOrNull { it.active }

    /** Set when the notification's card is tapped: the window opens the big player and takes it back. */
    var playerRequested by mutableStateOf(false)

    // What stands over all pages, one of each (`PlaylistEdits.kt`).
    var naming by mutableStateOf<Naming?>(null)
    var question by mutableStateOf<Question?>(null)
    var note by mutableStateOf<Note?>(null)

    private var connection: Connection? by mutableStateOf(null)
    /** Someone can see the app. */
    var inFront by mutableStateOf(false)
        private set
    private val loss = ServerLoss()
    /** The song stopped for want of the server, and nothing has been heard of it since. */
    var awaitsServer by mutableStateOf(false)
        private set
    /** Why the song of [part] does not play, as long as that is true. */
    fun problem(part: NowPart): String? = part.error.takeIf { awaitsServer || !ServerLoss.stopped(part.state) }
    private var soon: Job? = null
    private var coverOf: String? = null
    private var coming: Job? = null

    init {
        player.setLocale(locale)
        startVm.setOutsideNewReleases(requestsVm)
        searchVm.setOutsideSearch(requestsVm)
        if (active != null) {
            player.send(PlayerIntent.Restore)
            loadAll()
        }
        scope.launch { follow(core::changed) { parts -> if (parts has partAccounts()) accountsChanged() } }
        scope.launch { follow(signInVm::changed) { signIn = signInVm.view() } }
        scope.launch {
            follow(startVm::changed) { parts ->
                if (parts has partStartRails()) rails = off { startVm.rails() }
                if (parts has partStartStatus()) startStatus = off { startVm.status() }
            }
        }
        scope.launch {
            follow(player::changed) { parts ->
                if (parts has partPlayerNow()) nowChanged(off { player.now() })
                if (parts has partPlayerQueue()) queue = off { player.queue() }
                if (parts has partPlayerSleep()) sleep = off { player.sleep() }
                if (parts has partPlayerLyrics()) lyrics = off { player.lyrics() }
            }
        }
        for (model in listOf(library, search, edit, collection)) scope.launch { model.keepCurrent() }
        scope.launch { requests.keepCurrent() }
        scope.launch { snapshotFlow { connect.remote to connect.output }.drop(1).collect { host.show(nowCard()); cover() } }
        scope.launch { connect.keepCurrent() }
        scope.launch {
            // A wish that came true belongs on Start and into the library; whether there are wishes decides a row of Start.
            var changes = requests.view.libraryChanges
            var available = requests.view.availability is RequestsAvailability.On
            snapshotFlow { requests.view.libraryChanges to (requests.view.availability is RequestsAvailability.On) }.collect { (now, on) ->
                if (now != changes) { changes = now; startVm.send(StartIntent.Refresh); libraryVm.send(LibraryIntent.Refresh) }
                if (on != available) { available = on; startVm.send(StartIntent.OutsideChanged) }
            }
        }
        keepLyrics()
        scope.launch {
            follow(settingsVm::changed) {
                val before = settings
                settings = off { settingsVm.part() }
                keepLyrics()
                if (before.downloadedOnly != settings.downloadedOnly) libraryVm.send(LibraryIntent.DownloadedOnlyChanged)
            }
        }
        scope.launch {
            follow(smartVm::changed) {
                val before = smart
                smart = off { smartVm.view() }
                downloads.work()
                if (before.songsDone != smart.songsDone || before.usedBytes != smart.usedBytes) libraryVm.send(LibraryIntent.DownloadsChanged)
            }
        }
        watchNetwork()
    }

    /** The account whose library was opened: signing in again must not reset the order its user picked. */
    private var looked: String? = null

    /** Everything the signed-in account shows, from the start on. */
    private fun loadAll() {
        startVm.send(StartIntent.Load)
        libraryVm.send(LibraryIntent.Load)
        // The first look is "Zuletzt" (added and played, mixed), as on the iPhone (`LibraryModel.start`).
        if (looked != active?.key && libraryVm.view().sort == LibrarySort.RECENTLY_PLAYED) libraryVm.send(LibraryIntent.SetSort(LibrarySort.RECENT))
        looked = active?.key
        searchVm.send(SearchIntent.Load)
        requestsVm.send(RequestsIntent.Check)
        connectVm.send(ConnectIntent.Start)
        if (inFront) speakers.start()
        downloads.freeSpace()
        downloads.send(SmartDownloadsIntent.Refresh)
    }

    private val away = TimeAway()

    /** The app came to the front, or went away. */
    fun front(front: Boolean) {
        inFront = front
        if (front) downloads.front()
        if (front && !app.isTv) { followPlayer(); support.returned() }
        if (front) share.inFront()
        val now = SystemClock.elapsedRealtime()
        val stale = front && away.stale(now)
        if (!front) away.left(now)
        if (active == null) return
        connectVm.send(ConnectIntent.Foreground(front))
        requestsVm.send(RequestsIntent.Foreground(front))
        if (front) {
            if (stale) startVm.send(StartIntent.Refresh)
            requestsVm.send(RequestsIntent.Check)
            downloads.freeSpace()
            downloads.send(SmartDownloadsIntent.Refresh)
            speakers.start()
        } else {
            connectVm.send(ConnectIntent.SaveQueue)
            // Behind, the search is only for the group that plays.
            if (sonos == null) speakers.stop()
        }
    }

    private var asking: Job? = null

    /** Whoever supports Swiftly Player on this device wears its looks here too. A run of the proof asks nobody. */
    private fun followPlayer() {
        asking?.cancel()
        asking = scope.launch { looks.follow(if (MusicProof.runs) null else withContext(Dispatchers.IO) { PlayerNote.read(app) }) }
    }

    /** The app was left: the launcher's icon goes over to the look's. Not while music plays or the store's own page is up: the change closes the app's task. */
    fun leftScreen() { if (iconMoment.free && !now.playing && !support.pageOpen) AppIcons.wear(app, looks.wornIcon) }

    /** What is worth keeping on the device changed: planned again once it has settled. */
    private fun refreshDownloadsSoon() {
        soon?.cancel()
        soon = scope.launch { delay(SETTLE_MS); downloads.send(SmartDownloadsIntent.Refresh) }
    }

    fun send(intent: SignInIntent) = signInVm.send(intent)
    fun send(intent: StartIntent) = startVm.send(intent)
    fun send(intent: PlayerIntent) = player.send(intent)
    fun send(intent: MusicSettingsIntent) = settingsVm.send(intent)

    /** Phone and tablet have no switch for the lyrics any more: whoever had them off, here or on another device, has them again. */
    private fun keepLyrics() { if (!app.isTv && !settings.lyrics) settingsVm.send(MusicSettingsIntent.SetLyrics(true)) }

    val qualityLevels: List<UInt> by lazy { settingsVm.qualityLevels() }
    val crossfadeLevels: List<UInt> by lazy { settingsVm.crossfadeLevels() }
    val eqBandFrequencies: List<Float> by lazy { settingsVm.eqBandFrequencies() }
    val eqPresets: List<EqPreset> by lazy { settingsVm.eqPresets() }
    /** The server takes requests from this account, and they are not switched off in the settings: only then anything of them shows. */
    val requestsOn: Boolean get() = settings.requests && requests.view.availability is RequestsAvailability.On
    val online: Boolean get() = connection != Connection.NONE

    fun sleepMenu(): SleepMenu { sleep; return player.sleepMenu(locale) }
    private val sentences by lazy { MusicWords(locale) }
    fun words(notice: ConnectNotice): String = sentences.connectNotice(notice)

    fun switchTo(key: String) = core.switchTo(key)
    fun signOut(key: String) = core.signOut(key)

    /** Where the song stands now, in seconds: the clock runs from the core's anchor, nothing ticks. */
    fun position(now: NowPart = this.now): Double {
        val at = now.anchor.pos + now.anchor.rate * ((if (now.output is OutputTarget.Remote) connect.monoNow() else player.monoNow()) - now.anchor.monoAt)
        return at.coerceIn(0.0, maxOf(now.duration ?: Double.MAX_VALUE, 0.0))
    }

    fun album(id: String) = AlbumModel(core.albumVm(locale, id, player))

    /** The server has answered again, whoever noticed it. */
    fun serverReturned() {
        ServerReturn.happened()
        awaitsServer = stillLost(now)
    }

    private fun stillLost(part: NowPart) = loss.stands(part.trackId, ServerLoss.stopped(part.state), ServerReturn.round)

    private suspend fun nowChanged(next: NowPart) {
        val before = now
        now = next
        awaitsServer = stillLost(next)
        host.show(nowCard())
        // A song that starts belongs into the row of what was heard last.
        if (next.playing && (!before.playing || before.trackId != next.trackId)) {
            off { startVm.send(StartIntent.RecentChanged); libraryVm.send(LibraryIntent.RecentChanged) }
            refreshDownloadsSoon()
        }
        cover()
    }

    /** The cover for the system's card; for a song of this device the core takes its colours from it. */
    private fun cover() {
        val next = shown
        val track = next.trackId
        if (track == coverOf) return
        coverOf = track
        coming?.cancel()
        val url = next.cover?.large
        if (track == null || url == null) return
        coming = scope.launch {
            val picture = covers.awaited(url)
            if (coverOf != track) return@launch
            host.showCover(track, picture)
            val key = next.tintKey   // none for another device's song
            if (key != null && next.tint == null) off {
                val small = picture.rgba()
                player.coverSeen(key, small.bytes, small.width.toUInt(), small.height.toUInt())
            }
        }
    }

    private fun accountsChanged() {
        val before = active
        accounts = core.accounts().rows
        val next = active
        if (before?.key != next?.key) {
            player.send(PlayerIntent.AccountChanged)
            connectVm.send(ConnectIntent.Stop)
            // The core forgot them with the account.
            speakers.stop()
            settingsVm.send(MusicSettingsIntent.Reload)
            if (next != null) { connection?.let(downloads::network); loadAll() } else signInVm.send(SignInIntent.Reset)
        } else if (before?.expired == true && next?.expired == false) {
            player.send(PlayerIntent.AccountChanged)
            loadAll()
        }
    }

    private fun watchNetwork() {
        val manager = app.getSystemService(ConnectivityManager::class.java)
        if (manager.activeNetwork == null) report(Connection.NONE)
        manager.registerDefaultNetworkCallback(object : ConnectivityManager.NetworkCallback() {
            override fun onCapabilitiesChanged(network: Network, networkCapabilities: NetworkCapabilities) =
                report(if (networkCapabilities.hasTransport(NetworkCapabilities.TRANSPORT_CELLULAR)) Connection.CELLULAR else Connection.WIFI)

            override fun onLost(network: Network) = report(Connection.NONE)
        })
    }

    private fun report(next: Connection) {
        scope.launch {
            // The core starts out online.
            val wasOnline = connection != Connection.NONE
            if (connection == next) return@launch
            connection = next
            player.send(PlayerIntent.NetworkChanged(next))
            val online = next != Connection.NONE
            downloads.network(next)
            if (online == wasOnline) return@launch
            startVm.send(StartIntent.SetOnline(online))
            libraryVm.send(LibraryIntent.SetOnline(online))
            searchVm.send(SearchIntent.SetOnline(online))
            editVm.send(PlaylistEditIntent.SetOnline(online))
            if (online) serverReturned()
        }
    }

    private companion object {
        const val SETTLE_MS = 3000L

        fun installId(context: Context): String {
            val prefs = context.getSharedPreferences("musik", Context.MODE_PRIVATE)
            return prefs.getString("installId", null) ?: UUID.randomUUID().toString().also { prefs.edit().putString("installId", it).apply() }
        }

        fun words() = PlaybackTexts(channel = translated("Wiedergabe"), play = translated("Abspielen"), pause = translated("Pause"),
            next = translated("Nächster Titel"), previous = translated("Vorheriger Titel"), favourite = translated("Lieblingssongs"))

        fun openPlayer(context: Context): PendingIntent = PendingIntent.getActivity(
            context, 0, Intent(context, if (context.isTv) TvActivity::class.java else MainActivity::class.java).setAction(MainActivity.OpenPlayer),
            PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT)
    }
}

/** The album page's view model; besides what every page has it takes the colours of the cover. */
class AlbumModel(private val vm: AlbumVm) {
    var view: AlbumView by mutableStateOf(vm.view())
        private set
    private var loaded = false

    fun send(intent: AlbumIntent) = vm.send(intent)

    /** Loads the page once and keeps [view] current until the caller's scope ends. */
    suspend fun keepCurrent() {
        if (!loaded) { loaded = true; vm.send(AlbumIntent.Load) }
        follow(vm::changed) { view = off { vm.view() } }
    }

    suspend fun coverSeen(picture: Bitmap) = off {
        val small = picture.rgba()
        vm.coverSeen(small.bytes, small.width.toUInt(), small.height.toUInt())
    }
}
