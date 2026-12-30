import SwiftUI
import SwiftlyDesign
import SwiftlyMusicCore

/// **The ring of a running download** (the page's action row and a song's row): the quiet track and the accent arc from
/// twelve o'clock with the core's share; waiting is the empty track. A new share glides (`Theme.progressTravel`), it never springs.
struct DownloadRingMark: View {
    let state: DownloadState
    let size: CGFloat

    /// The arrow glyph's own line weight at this size.
    private var line: CGFloat { max(1.5, size / 11) }   // token-lint: allow ring stroke from the glyph side

    var body: some View {
        ZStack {
            Circle().strokeBorder(Theme.fontVeryQuiet.opacity(0.5), lineWidth: line)   // token-lint: allow ring track, text.tertiary at half
            Circle()
                .trim(from: 0, to: Self.share(state))
                .stroke(Theme.accent, style: StrokeStyle(lineWidth: line, lineCap: .round))
                .rotationEffect(.degrees(-90))
                .padding(line / 2)
                .animation(Theme.progressTravel, value: Self.share(state))
        }
        .frame(width: size, height: size)
    }

    /// Songs done of songs total (the core counts within the song by bytes); a running download never shows a bare 0.
    static func share(_ state: DownloadState) -> Double {
        guard case .loading(let done, let total) = state else { return 0 }
        guard total > 0 else { return 0.02 }   // token-lint: allow the first visible sliver of the ring
        return max(0.02, min(1, Double(done) / Double(total)))   // token-lint: allow the first visible sliver of the ring
    }

    static func spoken(_ state: DownloadState) -> String {
        if case .loading = state { return String(localized: "Lädt, \(Int((share(state) * 100).rounded())) Prozent") }
        return String(localized: "Download wartet")
    }
}

/// Where a song's download stands, before its time: the filled arrow in the accent once it is on the device, the small ring
/// while it loads, nothing otherwise.
struct RowDownloadMark: View {
    let state: DownloadState

    var body: some View {
        switch state {
        case .loaded:
            Image(icon: "arrow.down.circle.fill", size: PageMetric.loadedMark)
                .font(Theme.glyphInline)
                .foregroundStyle(Theme.accent)
                .accessibilityHidden(true)   // the row's label says "Geladen"
        case .waiting, .loading:
            DownloadRingMark(state: state, size: PageMetric.loadingRing).accessibilityHidden(true)
        case .failed:
            Image(icon: "exclamationmark.circle", size: PageMetric.loadedMark)
                .font(Theme.glyphInline)
                .foregroundStyle(Theme.error)
                .accessibilityHidden(true)
        case .notLoaded:
            EmptyView()
        }
    }
}

/// **The one mark of an album, playlist or song that lies whole on this iPhone**, always in front of the quiet line, in a
/// row and under a tile: the filled arrow in the accent. Not a button: loading and removing live in the menu.
struct DownloadedMark: View {
    var body: some View {
        Image(icon: "arrow.down.circle.fill", size: 13)
            .font(Theme.glyphInline)
            .foregroundStyle(Theme.accent)
            .accessibilityHidden(true)   // the row's label says "Geladen"
    }
}

extension DownloadState {
    /// What a row says about it, beside its title; nothing for a song that is not on the device.
    var rowWord: String? {
        switch self {
        case .notLoaded: nil
        case .waiting, .loading: DownloadRingMark.spoken(self)
        case .loaded: String(localized: "Geladen")
        case .failed: String(localized: "Laden fehlgeschlagen, erneut versuchen")
        }
    }

    /// The download runs or waits its turn: a tap or the menu stops it.
    var isUnderway: Bool {
        switch self {
        case .waiting, .loading: true
        default: false
        }
    }
}

/// **The question before a download leaves the device** (never throw a whole album away without asking): one
/// shared sheet for the album and playlist pages. Underway it asks "Laden abbrechen?", loaded it asks to remove; the
/// answer runs the page's one remove intent, the core stops or deletes.
struct RemoveDownloadSheet: View {
    @Binding var opened: Bool
    let state: DownloadState
    /// What goes, for the note.
    enum Subject {
        case album, playlist, songs
        /// The core's collection of the songs loaded one by one (its `SONGS_KEY` is "playlist:" and this id): no playlist of anybody's.
        static let singleSongsID = "swiftly-songs"
    }
    let subject: Subject
    let remove: () -> Void

    /// Several songs have a sentence of their own: the verb differs.
    private var note: String { Self.note(subject) }

    static func note(_ subject: Subject) -> String {
        switch subject {
        case .album: String(localized: "\(String(localized: "Das Album")) verschwindet von diesem iPhone. Auf dem Server bleibt alles.")
        case .playlist: String(localized: "\(String(localized: "Die Playlist")) verschwindet von diesem iPhone. Auf dem Server bleibt alles.")
        case .songs: String(localized: "Die Songs verschwinden von diesem iPhone. Auf dem Server bleibt alles.")
        }
    }

    var body: some View {
        ConfirmSheet(
            opened: $opened,
            title: state.isUnderway ? String(localized: "Download stoppen?") : String(localized: "Download entfernen?"),
            note: state.isUnderway ? nil : note,
            answers: [ConfirmAnswer(symbol: state.isUnderway ? "stop.circle" : "trash",
                                    text: state.isUnderway ? String(localized: "Stoppen") : String(localized: "Entfernen"),
                                    cautionary: !state.isUnderway, perform: remove)]
        )
    }
}
