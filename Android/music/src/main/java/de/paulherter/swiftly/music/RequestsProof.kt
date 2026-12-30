package de.paulherter.swiftly.music

import de.paulherter.swiftly.music.core.AlbumKind
import de.paulherter.swiftly.music.core.MissingRelease
import de.paulherter.swiftly.music.core.OutsideAlbum
import de.paulherter.swiftly.music.core.OutsideAlbumPage
import de.paulherter.swiftly.music.core.OutsideAlbumScreen
import de.paulherter.swiftly.music.core.OutsideArtist
import de.paulherter.swiftly.music.core.OutsideArtistPage
import de.paulherter.swiftly.music.core.OutsideArtistScreen
import de.paulherter.swiftly.music.core.OutsideItem
import de.paulherter.swiftly.music.core.OutsideKind
import de.paulherter.swiftly.music.core.OutsideSection
import de.paulherter.swiftly.music.core.OutsideTrack
import de.paulherter.swiftly.music.core.RequestItemState
import de.paulherter.swiftly.music.core.RequestLists
import de.paulherter.swiftly.music.core.RequestPhase
import de.paulherter.swiftly.music.core.RequestRow
import de.paulherter.swiftly.music.core.RequestStatus
import de.paulherter.swiftly.music.core.RequestsAvailability
import de.paulherter.swiftly.music.core.RequestsPart
import de.paulherter.swiftly.music.core.RequestsSearch

/**
 * **SCRIPTED FAKE, debug builds only** (iOS `HolenProof`): `MusicProofHolen` with a scene shows the pages of the requests without a
 * Swiftly Engine. It replaces the requests part with made-up items in every state and adds made-up hits and missing releases to the
 * real pages. No request is ever sent.
 */
internal object RequestsProof {
    val scene: String? get() = MusicProof["MusicProofHolen"]

    /** The page a scene opens. */
    val route: MusicRoute?
        get() = when (scene) {
            "album" -> MusicRoute.OutsideAlbum("album:proof-${maxOf(MusicProof["MusicProofHolenKey"]?.toIntOrNull() ?: 1, 1)}")
            "artist" -> MusicRoute.OutsideArtist(ARTIST)
            "fetching" -> MusicRoute.Fetching
            "approvals" -> MusicRoute.Approvals
            else -> null
        }

    private class Fake(val item: OutsideItem, val status: RequestStatus, val label: String, val detail: String? = null, val canRequest: Boolean = false)

    private fun item(n: Int, title: String, kind: OutsideKind = OutsideKind.SINGLE) =
        OutsideItem(key = "album:proof-$n", kind = kind, title = title, line = (if (kind == OutsideKind.ALBUM) "Album" else "Single") + " · 2026", year = 2026, imageUrl = null, inLibrary = false)

    private val items by lazy {
        listOf(
            Fake(item(1, "you seem pretty sad for a girl so in love", OutsideKind.ALBUM), RequestStatus.Idle, "Anfragen", canRequest = true),
            Fake(item(2, "take me home (4 christmas)"), RequestStatus.Processing, "Wird geladen"),
            Fake(item(3, "expectations"), RequestStatus.Pending, "Wartet auf Freigabe"),
            Fake(item(4, "serena joy"), RequestStatus.Idle, "Anfragen", canRequest = true),
            Fake(item(5, "the cure"), RequestStatus.Available, "In deiner Bibliothek"),
            Fake(item(6, "drop dead"), RequestStatus.Failed(null), "Fehlgeschlagen", canRequest = true),
            Fake(item(7, "limit"), RequestStatus.QuotaReached, "Limit erreicht", "Dein Limit ist aufgebraucht."),
        )
    }

    /** What the search finds outside the library. */
    fun outside(real: List<OutsideItem>): List<OutsideItem> = if (scene == null) real else items.take(3).map { it.item }

    fun missing(real: List<MissingRelease>): List<MissingRelease> = if (scene == null || real.isNotEmpty()) real else items.map {
        MissingRelease(key = it.item.key, title = it.item.title, year = 2026, kind = if (it.item.kind == OutsideKind.ALBUM) AlbumKind.ALBUM else AlbumKind.SINGLE, imageUrl = null, artist = "",
                       imageAuth = null, phase = RequestPhase.IDLE)
    }

    private fun row(id: String, fake: Fake, status: RequestStatus, label: String, waits: Boolean) = RequestRow(
        id = id, key = fake.item.key, kind = fake.item.kind, title = fake.item.title, line = NAME, imageUrl = null, status = status, label = label, detail = fake.detail.takeIf { !waits },
        percent = null, albumSearch = null, createdAt = null, canWithdraw = !waits && status is RequestStatus.Pending, canDecide = waits, canRetry = !waits && fake.canRequest, busy = false, person = null)

    /** The made-up part; null without a scene. */
    val part: RequestsPart? by lazy {
        if (scene == null) return@lazy null
        val asked = items.filter { it.status !is RequestStatus.Idle }
        val tracks = listOf("drop dead" to "3:44", "stupid song" to "3:29", "serena joy" to "2:58", "the cure" to "3:12").mapIndexed { at, (title, length) ->
            OutsideTrack(key = "track:proof-$at", disc = 1u, index = (at + 1).toUInt(), title = title, duration = length, inLibrary = false)
        }
        // One page per item, so every state of the button can be looked at (`MusicProofHolenKey` 3).
        val albums = items.map {
            OutsideAlbumPage(it.item.key, OutsideAlbumScreen.Loaded(OutsideAlbum(
                key = it.item.key, title = it.item.title, artist = NAME, artistKey = ARTIST, kindLabel = if (it.item.kind == OutsideKind.ALBUM) "Album" else "Single", year = 2026,
                imageUrl = null, tracks = tracks, inLibrary = false, libraryId = null)))
        }
        val artist = OutsideArtist(key = ARTIST, name = NAME, line = null, imageUrl = null, libraryId = null,
            sections = listOf(OutsideSection("Alben", items.take(3).map { it.item }), OutsideSection("Singles und EPs", items.drop(3).map { it.item })))
        RequestsPart(
            availability = RequestsAvailability.On(manage = true, autoApprove = false, quota = null, quotaDays = 0u), imageAuth = null, imageBase = null, search = RequestsSearch.Idle,
            artists = listOf(OutsideArtistPage(ARTIST, OutsideArtistScreen.Loaded(artist))), albums = albums,
            states = asked.map { RequestItemState(it.item.key, it.status, it.label, it.detail, it.canRequest) } + RequestItemState("track:proof-2", RequestStatus.Processing, "Wird geladen", null, false),
            lists = RequestLists.Loaded(
                mine = asked.mapIndexed { at, fake -> row("proof-$at", fake, fake.status, fake.label, waits = false) },
                waiting = asked.take(3).mapIndexed { at, fake -> row("wait-$at", fake, RequestStatus.Pending, "Wartet auf Freigabe", waits = true) }),
            mineTitle = "Meine Anfragen", waitingTitle = "Wartet auf Freigabe", emptyText = "Noch nichts angefragt.", requestLabel = "Anfragen", withdrawLabel = "Zurückziehen",
            approveLabel = "Freigeben", declineLabel = "Ablehnen", arrivals = emptyList(), libraryChanges = 0uL, notice = null)
    }

    private const val ARTIST = "artist:proof-1"
    private const val NAME = "Olivia Rodrigo"
}
