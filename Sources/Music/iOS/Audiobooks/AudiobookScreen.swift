import SwiftlyDesign
import SwiftUI
import SwiftlyDesign
import SwiftlyMusicCore

/// **One Hörbuch** on the core's `audiobook:<id>` list: the album page's centred head (cover, title, author, the cover's
/// tint as a wash), one Abspielen button (a book has no shuffle) and the parts in order. A tap on a part starts the book
/// from that part. Loading / empty / offline / error come from the core. A book that was started (`AutoBook`: progress,
/// not finished) says Fortsetzen; the core plays it from its place.
///
/// Feel (ui-gefuehl): rows press with `PressRow`, the wash fades in when the tint exists, a play tap only starts playback.
struct AudiobookScreen: View {
    /// `audiobook:<id>`.
    let node: String
    let bottomClearance: CGFloat
    let back: () -> Void

    @State private var scroll = DeepScroll()
    @State private var feeder = CoverTintFeeder.shared
    @Environment(\.horizontalSizeClass) private var sizeClass
    private let model = AppCore.shared.session.audiobooksModel()

    var body: some View {
        let list = model.lists[node]
        let book = model.lists[AudiobooksModel.booksNode].flatMap { _ in model.books(of: AudiobooksModel.booksNode).first { $0.id == node } }
        let tint = feeder.tint(for: node)
        ZStack(alignment: .top) {
            Theme.reason.ignoresSafeArea()
            ScrollView {
                // One over the other, so the placeholder fades out under the page.
                ZStack(alignment: .top) { content(list, book: book) }
                    .animation(Theme.reveal, value: Self.loads(list))
                    .musicReadColumn(wide: Theme.isWide(sizeClass))
                    .padding(.bottom, bottomClearance)
                    .deepWash(scroll, fill: tint.map { Color(rgb: $0.headerTop) } ?? .clear, deep: tint.map { Color(rgb: $0.deep) } ?? .clear) { AlbumWash(tint: tint) }
            }
            .pageBounce()
            .trackDeepScroll(scroll)
            .deepPageHeader(title: list?.title ?? book?.title, scroll: scroll, back: back) {}
        }
        .toolbar(.hidden, for: .navigationBar)
        .background(MusicSwipeBack())
        // A cover-led page: its accent is the cover's, as on the album page.
        .environment(\.pageAccent, tint?.pageAccent)
        .task(id: node) {
            // The book's own card (cover, author) comes from the list of books; the parts from its own node.
            model.open(AudiobooksModel.booksNode)
            model.open(node)
            await model.observe()
        }
    }

    @ViewBuilder
    private func content(_ list: AutoListView?, book: AutoNode?) -> some View {
        switch list?.state {
        case nil, .loading:
            AlbumPlaceholder().transition(.opacity)
        case .ready:
            let parts = model.books(of: node).filter { $0.kind == .song }
            VStack(spacing: 0) {
                head(list, book: book, playable: !parts.isEmpty)
                LazyVStack(spacing: 0) {
                    ForEach(Array(parts.enumerated()), id: \.element.id) { index, part in
                        Button { model.play(part.id) } label: { BookPartRow(index: index + 1, part: part) }
                            .buttonStyle(Theme.PressRow())
                    }
                }
                .padding(.top, 14)   // token-lint: allow head to list, 20 minus the row's own air
            }
            .transition(.opacity)
        case .empty(let title, _):
            VStack(spacing: 0) {
                head(list, book: book, playable: false)
                Text(verbatim: title)
                    .growing(Theme.categoryLargeStep)
                    .foregroundStyle(Theme.fontQuiet)
                    .multilineTextAlignment(.center)
                    .padding(.horizontal, Theme.edgeSpacing)
                    .padding(.top, 40)   // token-lint: allow empty line under the head
            }
            .transition(.opacity)
        case .offline(let title, _, let retry):
            OfflineMessage(title: title, retry: retry, action: { model.retry(node) }).transition(.opacity)
        case .error(let message, let retry):
            LoadFailed(title: String(localized: "Server ist abgetaucht"), line: message, retry: retry, action: { model.retry(node) }).transition(.opacity)
        }
    }

    private static func loads(_ list: AutoListView?) -> Bool {
        switch list?.state {
        case nil, .loading: true
        default: false
        }
    }

    private func head(_ list: AutoListView?, book: AutoNode?, playable: Bool) -> some View {
        VStack(spacing: AlbumMetric.headGap) {
            Group {
                if let book {
                    BookCover(node: book, side: AlbumMetric.cover)
                } else {
                    SwiftlySkeleton(corner: 0, fill: Theme.area).frame(width: AlbumMetric.cover, height: AlbumMetric.cover)
                }
            }
            .clipShape(RoundedRectangle(cornerRadius: AlbumMetric.coverCorner, style: .continuous))
            .pageCoverFinish()
            VStack(spacing: AlbumMetric.textGap) {
                Text(verbatim: list?.title ?? book?.title ?? "")
                    .growing(20, .semibold)   // token-lint: allow Theme.rail, growing
                    .tracking(Theme.lockSection)
                    .foregroundStyle(Theme.font)
                    .multilineTextAlignment(.center)
                    .lineLimit(3)
                    .accessibilityAddTraits(.isHeader)
                if let author = book?.subtitle {
                    Text(verbatim: author)
                        .growing(Theme.bodyLargeStep)
                        .foregroundStyle(feeder.tint(for: node)?.pageAccent ?? Theme.accent)
                        .multilineTextAlignment(.center)
                        .lineLimit(2)
                }
            }
            if playable {
                let started = (book?.book).map { $0.progressSecs > 0 && !$0.finished } ?? false
                Button { model.play(node) } label: {
                    Text(verbatim: started ? String(localized: "Fortsetzen") : String(localized: "Abspielen (Musik)"))
                }
                    .buttonStyle(SwiftlyButtonStyle(.play, look: .music))
            }
        }
        .padding(.top, AlbumMetric.headTop)
        .padding(.horizontal, Theme.edgeSpacing)
        .frame(maxWidth: .infinity)
    }
}

/// A part of a book: its number, title and the quiet line the core gives it; the playing part in the page's accent.
private struct BookPartRow: View {
    let index: Int
    let part: AutoNode
    @Environment(\.pageAccent) private var pageAccent

    var body: some View {
        HStack(spacing: AlbumMetric.rowGap) {
            Group {
                if part.playing {
                    MusicPlayingBars(size: 16).foregroundStyle(pageAccent ?? Theme.accent)
                } else {
                    Text(verbatim: "\(index)").growing(Theme.captionDefaultStep).monospacedDigit().lineLimit(1).minimumScaleFactor(0.8).foregroundStyle(Theme.fontVeryQuiet)
                }
            }
            .frame(width: AlbumMetric.numberWidth)
            VStack(alignment: .leading, spacing: 2) {   // token-lint: allow draft 8 title to line
                Text(verbatim: part.title)
                    .growing(Theme.bodyLargeStep)
                    .foregroundStyle(part.playing ? (pageAccent ?? Theme.accent) : Theme.font)
                    .lineLimit(2)
                if let line = part.subtitle {
                    Text(verbatim: line).growing(Theme.captionDefaultStep).foregroundStyle(Theme.fontQuiet).lineLimit(1)
                }
            }
            .frame(maxWidth: .infinity, alignment: .leading)
        }
        .padding(.horizontal, Theme.edgeSpacing)
        .frame(minHeight: AlbumMetric.rowHeight)
        .contentShape(Rectangle())
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(Text(verbatim: [part.title, part.subtitle].compactMap { $0 }.joined(separator: ", ")))
        .accessibilityAddTraits(part.playing ? .isSelected : [])
    }
}
