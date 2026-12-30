import TVServices

/// Fills the Top Shelf of Swiftly Music. As in the Player (`Sources/TopShelf`) it asks no server: it reads what the app stored
/// when Start last loaded, because the system gives it only a fraction of a second.
final class MusicShelfProvider: TVTopShelfContentProvider {

    /// The completion handler and not `async`: `TVTopShelfContent` is not `Sendable` (see `ShelfProvider`).
    override func loadTopShelfContent(completionHandler: @escaping (TVTopShelfContent?) -> Void) {
        guard let preview = MusicShelf.shelf.read(), !preview.categories.isEmpty else {
            completionHandler(nil)
            return
        }
        let collections = preview.categories.map { category in
            let items = category.entries.map { entry -> TVTopShelfSectionedItem in
                // The same mix can stand in both rows.
                let item = TVTopShelfSectionedItem(identifier: category.title + "\n" + entry.id)
                item.title = entry.title
                item.imageShape = .square
                if let picture = MusicShelf.shelf.picture(entry) {
                    item.setImageURL(picture, for: .screenScale1x)
                    item.setImageURL(picture, for: .screenScale2x)
                }
                item.displayAction = MusicShelf.address(entry.id, .open).map(TVTopShelfAction.init(url:))
                item.playAction = MusicShelf.address(entry.id, .play).map(TVTopShelfAction.init(url:))
                return item
            }
            let collection = TVTopShelfItemCollection(items: items)
            collection.title = category.title
            return collection
        }
        completionHandler(TVTopShelfSectionedContent(sections: collections))
    }
}
