import SwiftUI
import SwiftlyMusicCore

/// One tile of the Apple TV pages, whatever part of the core it comes from: the start grid, a rail, "Mehr von".
struct MusicTVEntry: Identifiable, Equatable {
    let id: String
    let target: TileTarget
    let title: String
    let line: String?
    var images: ImageUrls?
    var mosaic: [ImageUrls] = []
    var tintKey: String?
    let trackCount: UInt32?
    /// Its artists, where the core's row names them (Bibliothek and Suche); a tile of Start and an album card name one.
    var artists: [ArtistRef] = []
    var artistId: String?
    /// The heart, where the core knows it.
    var favourite: Bool?

    init(_ tile: Tile) {
        id = tile.rowKey
        target = tile.target
        title = tile.title
        line = tile.line
        images = tile.images
        mosaic = tile.mosaic
        tintKey = tile.tintKey
        trackCount = tile.trackCount
        artistId = tile.artistId
        favourite = tile.favourite
    }

    init(_ item: StartGridItem) {
        id = item.id
        target = item.target
        title = item.title
        images = item.image
        tintKey = item.tintKey
        trackCount = item.trackCount
        artistId = item.artistId
        favourite = item.favourite
        line = item.line ?? Self.songs(item.trackCount) ?? Self.word(item.kind)
    }

    /// "Weiterhören" as Start and the Top Shelf show it. The core's grid knows no picture of a mix, the rail "Deine Mixe" does.
    static func grid(_ rails: RailsPart, most: Int) -> [MusicTVEntry] {
        let mixes = rails.rails.first { $0.kind == .mixes }?.tiles ?? []
        return rails.grid.prefix(most).map { item in
            var entry = MusicTVEntry(item)
            if entry.images == nil, let mix = mixes.first(where: { $0.target == item.target }) {
                (entry.images, entry.mosaic, entry.tintKey) = (mix.images, mix.mosaic, mix.tintKey)
            }
            return entry
        }
    }

    init(_ card: AlbumCard) {
        id = card.rowKey
        target = .collection(collection: CollectionRef(kind: .album, id: card.id, title: card.title, image: nil, time: nil, albumKind: card.kind))
        title = card.title
        line = card.line
        images = card.images
        tintKey = card.tintKey
        trackCount = card.trackCount
        artistId = card.artistId
        favourite = card.favourite
    }

    /// An album, a playlist or an artist of Bibliothek and Suche; a song is a row, not a tile.
    init?(_ row: EntityRow) {
        let kind: CollectionKind
        switch row.kind {
        case .album: kind = .album
        case .playlist: kind = .playlist
        case .artist: kind = .artist
        case .song: return nil
        }
        id = row.key
        target = .collection(collection: CollectionRef(kind: kind, id: row.id, title: row.title, image: nil, time: nil, albumKind: nil))
        title = row.title
        // An artist's tile has its name alone.
        line = kind == .artist ? nil : row.line
        images = row.images
        tintKey = row.tintKey
        trackCount = row.trackCount
        if kind == .album {
            artists = row.artists
            artistId = row.artistId
            favourite = row.favourite
        }
    }

    /// Lieblingssongs as the core pins it above the playlists.
    init(favourites: PinnedView) {
        id = "favourites"
        target = .favourites
        title = favourites.title
        line = favourites.line
        images = nil
        tintKey = nil
        trackCount = nil
    }

    /// A release the library lacks of an artist.
    init(_ release: MissingRelease) {
        let kind: String? = switch release.kind {
        case .album: String(localized: "Album")
        case .ep: "EP"
        case .single: String(localized: "Single")
        default: nil
        }
        let words = [kind, release.year.map { String($0) }].compactMap { $0 }.joined(separator: " · ")
        self.init(outside: release.key, title: release.title, line: words.isEmpty ? nil : words, imageUrl: release.imageUrl, artist: false)
    }

    /// A hit outside the library. `year`: on the artist's own page the heading names the kind, so only the year stands there.
    init(_ item: OutsideItem, year: Bool = false) {
        let line = year ? item.year.map { String($0) } ?? item.line : item.line
        self.init(outside: item.key, title: item.title, line: item.kind == .artist ? nil : line, imageUrl: item.imageUrl, artist: item.kind == .artist)
    }

    /// A row of "Anfragen".
    init(_ row: RequestRow) {
        self.init(outside: row.key, title: row.title, line: row.line, imageUrl: row.imageUrl, artist: row.kind == .artist)
    }

    /// What has arrived. Its picture is the core's, else the one from the list of requests.
    init(_ arrival: RequestArrival, imageUrl: String?) {
        self.init(outside: arrival.key, title: arrival.title, line: arrival.line, imageUrl: imageUrl, artist: arrival.kind == .artist)
    }

    /// The Engine lends its pictures; the cache gets the header it wants before the picture is drawn.
    @MainActor func lent() -> MusicTVEntry {
        if let url = images?.px600 { images?.lend(AppCore.shared.session.requests.imageAuth(for: url)) }
        return self
    }

    private init(outside key: String, title: String, line: String?, imageUrl: String?, artist: Bool) {
        id = key
        target = .outside(key: key)
        self.title = title
        self.line = line
        images = imageUrl.map { ImageUrls(px120: nil, px300: $0, px600: $0, px1000: nil, px1200: nil) }
        tintKey = nil
        trackCount = nil
        outsideArtist = artist
    }

    private var outsideArtist = false
    var isArtist: Bool { if case .collection(let collection) = target { collection.kind == .artist } else { outsideArtist } }
    var isFavourites: Bool { if case .favourites = target { true } else { false } }
    /// Outside the library: a press asks the Engine for it (`MusicTVPlay.ask`).
    var isOutside: Bool { if case .outside = target { true } else { false } }
    var symbol: String { isArtist ? NoCover.person : NoCover.music }

    /// The line under the title in the hero: the quiet line, and the songs where it does not say them already.
    var facts: String {
        let songs = Self.songs(trackCount)
        return [line, songs == line ? nil : songs].compactMap { $0 }.filter { !$0.isEmpty }.joined(separator: " · ")
    }

    var outsideKey: String? { if case .outside(let key) = target { key } else { nil } }

    private static func songs(_ count: UInt32?) -> String? {
        count.map { String(localized: "\(Int($0)) Songs") }
    }

    private static func word(_ kind: GridKind) -> String? {
        switch kind {
        case .album: String(localized: "Album")
        case .playlist: String(localized: "Playlist")
        case .artist, .favourites, .mix: nil
        }
    }
}

extension ImageUrls {
    /// Hands the picture cache the header a picture lent by the Engine wants; call before it is drawn.
    @MainActor func lend(_ auth: String?) {
        guard let auth else { return }
        for tier in [px120, px300, px600, px1000, px1200] {
            if let url = tier.flatMap(URL.init(string:)) { ImageCache.shared.lend(auth, to: url) }
        }
    }
}

/// One song of a list with covers: a playlist, a mix, Top-Songs, Bibliothek, a hit.
struct MusicTVSong: Identifiable, Equatable {
    /// The same song may stand in a list twice: this is the row's own key.
    let id: String
    /// Where it stands in the core's list, or the song's own id where the core plays by id.
    let place: Place
    let title: String
    let line: String?
    let time: String?
    let album: String?
    let images: ImageUrls?
    let tintKey: String?
    let playing: Bool
    /// The song's own id, its heart and where it leads, for its menu.
    let track: String
    let favourite: Bool
    let albumId: String?
    let artists: [ArtistRef]
    let artistId: String?

    enum Place: Equatable { case index(Int), track(String) }
    /// The core's key of the row, for lists.
    var rowKey: String { id }

    init(_ row: SongRow) {
        id = row.rowKey
        place = .index(Int(row.index))
        title = row.title
        line = row.line
        time = row.duration
        album = row.album
        images = row.images
        tintKey = row.tintKey
        playing = row.playing
        track = row.id
        favourite = row.favourite
        albumId = row.albumId
        artists = row.artists
        artistId = row.artistId
    }

    init(_ row: EntityRow) {
        id = row.key
        place = .track(row.id)
        title = row.title
        line = row.line
        time = row.duration
        album = row.album
        images = row.images
        tintKey = row.tintKey
        playing = row.playing
        track = row.id
        favourite = row.favourite
        albumId = row.albumId
        artists = row.artists
        artistId = row.artistId
    }

    /// A song of an album: the row draws itself, this is for its menu.
    init(_ row: TrackRow) {
        id = row.id
        place = .index(Int(row.index))
        title = row.title
        line = row.extraArtists
        time = row.duration
        album = nil
        images = nil
        tintKey = nil
        playing = row.playing
        track = row.id
        favourite = row.favourite
        albumId = nil
        artists = row.artists
        artistId = row.artistId
    }
}
