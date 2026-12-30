import CryptoKit
import JellyfinKit
import SwiftUI
import SwiftlyDesign
import SwiftlyMusicCore

/// **What stands behind a cover of the Top Shelf**, as the text of an address and back. Only what has a page on Apple TV.
enum MusicShelfLink {
    static func text(_ target: TileTarget) -> String? {
        var parts = URLComponents()
        func set(_ kind: String, id: String? = nil, name: String? = nil) {
            parts.queryItems = [URLQueryItem(name: "art", value: kind)] + (id.map { [URLQueryItem(name: "id", value: $0)] } ?? [])
                + (name.map { [URLQueryItem(name: "name", value: $0)] } ?? [])
        }
        switch target {
        case .collection(let one):
            switch one.kind {
            case .album: set("album", id: one.id, name: one.title)
            case .artist: set("artist", id: one.id, name: one.title)
            case .playlist: set("playlist", id: one.id, name: one.title)
            case .audiobook: return nil
            }
        case .favourites: set("favourites")
        case .genre(let name): set("genre", name: name)
        case .mix(.artist(let id, let name)): set("artist-mix", id: id, name: name)
        case .mix(.genre(let name)): set("genre-mix", name: name)
        case .outside: return nil
        }
        return parts.percentEncodedQuery
    }

    static func target(_ url: URL) -> TileTarget? {
        let items = URLComponents(url: url, resolvingAgainstBaseURL: false)?.queryItems ?? []
        func value(_ name: String) -> String? { items.first { $0.name == name }?.value.flatMap { $0.isEmpty ? nil : $0 } }
        func collection(_ kind: CollectionKind) -> TileTarget? {
            value("id").map { .collection(collection: CollectionRef(kind: kind, id: $0, title: value("name") ?? "", image: nil, time: nil, albumKind: nil)) }
        }
        switch value("art") {
        case "album": return collection(.album)
        case "artist": return collection(.artist)
        case "playlist": return collection(.playlist)
        case "favourites": return .favourites
        case "genre": return value("name").map { .genre(name: $0) }
        case "artist-mix": return value("id").map { .mix(target: .artist(id: $0, name: value("name") ?? "")) }
        case "genre-mix": return value("name").map { .mix(target: .genre($0)) }
        default: return nil
        }
    }
}

/// A press on the Top Shelf, kept until the places are there: it can be what launched the app.
@MainActor
@Observable
final class MusicTVShelfPress {
    static let shared = MusicTVShelfPress()

    struct Wish: Equatable {
        let id = UUID()
        let target: TileTarget
        let way: MusicShelf.Way
    }
    var wish: Wish?

    func take(_ url: URL) {
        guard url.scheme == MusicShelf.scheme, let way = url.host().flatMap(MusicShelf.Way.init(rawValue:)),
              let target = MusicShelfLink.target(url) else { return }
        wish = Wish(target: target, way: way)
    }
}

/// **Stores the Top Shelf**: "Weiterhören" and "Deine Mixe" as Start shows them, each time they change, with their covers from the
/// app's own store. Another account or none: gone at once, the home screen is there for everyone in the room.
struct MusicTVShelfFill: ViewModifier {
    let session: MusicSession

    /// As many as the Player puts in a row.
    private static let most = 8
    private nonisolated static let side = 600   // token-lint: allow pixels of the stored cover

    private struct Row: Equatable {
        let title: String
        let entries: [MusicTVEntry]
    }

    private struct Shown: Equatable {
        let account: String?
        let rows: [Row]
    }

    private var account: String? { session.accounts.rows.first(where: \.active)?.key }

    private var shown: Shown {
        guard session.isSignedIn, case .content = session.start.status else { return Shown(account: account, rows: []) }
        let rails = session.start.rails
        var rows: [Row] = []
        let mixes = rails.rails.first { $0.kind == .mixes }
        let made = (mixes?.tiles ?? []).map { MusicTVEntry($0) }
        if !rails.grid.isEmpty {
            rows.append(Row(title: String(localized: "Weiterhören"), entries: MusicTVEntry.grid(rails, most: Self.most)))
        }
        if let mixes, !made.isEmpty { rows.append(Row(title: mixes.title, entries: Array(made.prefix(Self.most)))) }
        return Shown(account: account, rows: rows)
    }

    func body(content: Content) -> some View {
        let shown = shown
        content
            .onChange(of: shown.account) { old, new in if old != nil, old != new { MusicShelf.shelf.wipe() } }
            .task(id: shown) { await store(shown.rows) }
    }

    /// What a cover is made of.
    private enum Source: Sendable {
        case one(URL)
        case four([URL])
        case ready(Data)
    }

    private func store(_ rows: [Row]) async {
        guard !rows.isEmpty else { return }
        let turn = MusicShelf.shelf.now
        // Start changes a few times in a row while it loads.
        guard (try? await Task.sleep(for: .seconds(1))) != nil else { return }
        var sources: [String: Source] = [:]
        let categories = rows.map { row in
            ShelfCategory(title: row.title, landscape: false, entries: row.entries.compactMap { entry in
                guard let link = MusicShelfLink.text(entry.target) else { return nil }
                let source = Self.source(entry)
                if let source { sources[source.name] = source.made }
                return ShelfEntry(id: link, title: entry.title, subline: entry.line, picture: source?.name, progress: nil)
            })
        }.filter { !$0.entries.isEmpty }
        let from = sources
        // Off the main actor, and never two at once: an older round makes way and is over before the newer one writes.
        let before = Self.running
        before?.cancel()
        Self.running = Task.detached(priority: .utility) {
            await before?.value
            guard !Task.isCancelled else { return }
            await MusicShelf.shelf.fill(ShelfPreview(categories: categories), turn: turn, name: \.picture) { entry in
                switch entry.picture.flatMap({ from[$0] }) {
                case .one(let url): await ImageStore.bytes(of: url)
                case .four(let urls): await Self.mosaic(urls)
                case .ready(let data): data
                case nil: nil
                }
            }
            AppLog.writeOut("[Regal] \(categories.map(\.entries.count)) Einträge · \(MusicShelf.shelf.finding())")
        }
    }

    @MainActor private static var running: Task<Void, Never>?

    /// The same picture as on Start (`MusicTVArt`), and a file name that changes with it.
    @MainActor private static func source(_ entry: MusicTVEntry) -> (name: String, made: Source)? {
        if entry.isFavourites { return drawn("herz", HeartCover(side: CGFloat(side))) }
        func address(_ urls: ImageUrls) -> URL? { urls.tier(pixels: CGFloat(side)) }
        if entry.mosaic.showsFour {
            let four = entry.mosaic.prefix(4).compactMap(address)
            if four.count == 4 { return (fileName(four), .four(four)) }
        }
        if let one = (entry.images ?? entry.mosaic.first).flatMap(address) { return (fileName([one]), .one(one)) }
        // Without a file the home screen shows an empty field that seems to load.
        return drawn("leer-" + entry.symbol, MusicTVNoCover(side: CGFloat(side), symbol: entry.symbol))
    }

    @MainActor private static func drawn(_ name: String, _ picture: some View) -> (name: String, made: Source)? {
        let renderer = ImageRenderer(content: picture)
        renderer.scale = 1
        return renderer.uiImage?.jpegData(compressionQuality: 0.9).map { (name, .ready($0)) }
    }

    /// Never the address itself: it can hold the sign-in.
    private static func fileName(_ urls: [URL]) -> String {
        let text = urls.map { ImageKey.of($0) }.joined(separator: "\n")
        return SHA256.hash(data: Data(text.utf8)).prefix(16).map { String(format: "%02x", $0) }.joined()
    }

    /// Four covers in one square.
    nonisolated private static func mosaic(_ urls: [URL]) async -> Data? {
        var covers: [UIImage] = []
        for url in urls {
            guard let cover = await ImageStore.bytes(of: url).flatMap(UIImage.init(data:)) else { return nil }
            covers.append(cover)
        }
        let half = CGFloat(side) / 2
        let format = UIGraphicsImageRendererFormat()
        format.scale = 1
        format.opaque = true
        return UIGraphicsImageRenderer(size: CGSize(width: half * 2, height: half * 2), format: format).jpegData(withCompressionQuality: 0.9) { _ in
            for (at, cover) in covers.enumerated() {
                cover.draw(in: CGRect(x: at % 2 == 0 ? 0 : half, y: at < 2 ? 0 : half, width: half, height: half))
            }
        }
    }
}
