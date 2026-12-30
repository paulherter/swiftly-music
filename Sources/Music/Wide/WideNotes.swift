import SwiftlyDesign
import SwiftlyMusicCore
import SwiftUI

/// What a page has to say: its model's one sentence, taken up by the shell so every short note stands in the same place.
@MainActor
@Observable
final class WidePageNote {
    static let shared = WidePageNote()

    struct Note: Equatable {
        let owner: UUID
        let text: String
        let seen: @MainActor () -> Void

        static func == (a: Note, b: Note) -> Bool { a.owner == b.owner && a.text == b.text }
    }

    fileprivate(set) var note: Note?

    func say(_ text: String?, owner: UUID, seen: @escaping @MainActor () -> Void) {
        if let text { note = Note(owner: owner, text: text, seen: seen) } else if note?.owner == owner { note = nil }
    }
}

/// Hands a page's sentence to the shell.
struct WidePageNotice: ViewModifier {
    let text: String?
    let dismiss: @MainActor () -> Void
    @State private var owner = UUID()

    func body(content: Content) -> some View {
        content
            .onChange(of: text, initial: true) { _, text in WidePageNote.shared.say(text, owner: owner, seen: dismiss) }
            .onDisappear { WidePageNote.shared.say(nil, owner: owner, seen: {}) }
    }
}

/// **The one place of the wide layout's short notes**, over the floating player: three seconds, longer with a button, one at a
/// time. The next one waits until the place is free. The phone shows the same sentences under the clock.
struct WideNotes: View {
    let now: NowPlayingSource?
    /// The big player says itself why its song does not play.
    var problems = true
    /// The player's sentence was read; the next failure shows again.
    @State private var read = false
    private let session = AppCore.shared.session

    private struct Note {
        let id: String
        let text: String
        var button: (label: String, run: () -> Void)?
        let close: () -> Void
    }

    private var note: Note? {
        let edit = session.playlistEditModel()
        if let toast = edit.toast {
            return Note(id: "edit-\(toast.id)", text: toast.message, button: toast.actionLabel.map { (label: $0, run: { edit.runToastAction() }) }) { edit.dismissToast(toast.id) }
        }
        if let connect = session.connect, let notice = connect.notice {
            if case .notResponding(let device) = notice {
                return Note(id: "device", text: String(localized: "„\(device)“ antwortet nicht."), button: (label: String(localized: "Hier weiterhören"), run: { connect.playHere() })) {
                    connect.dismissNotice()
                }
            }
            return Note(id: "device", text: ConnectNoticeBar.words(notice)) { connect.dismissNotice() }
        }
        if session.requests.isOn, let text = session.requests.part.notice { return Note(id: "requests", text: text) { session.requests.dismissNotice() } }
        if let text = session.smartDownloads.view.notice { return Note(id: "download", text: text) { session.smartDownloads.dismissNotice() } }
        if problems, !read, let now, let text = now.problem {
            return Note(id: "player-problem", text: text) { read = true; now.onProblemSeen() }
        }
        if let page = WidePageNote.shared.note { return Note(id: "page", text: page.text) { page.seen() } }
        return nil
    }

    var body: some View {
        let note = note
        ZStack {
            if let note {
                SwiftlyToast(text: note.text, placement: .bottom,
                             action: note.button.map { SwiftlyToastAction(label: Text(verbatim: $0.label), run: $0.run) }, close: note.close)
                    .fixedSize(horizontal: false, vertical: true)
                    .padding(.bottom, -SwiftlyPartsTheme.toastBottom)   // its distance is the shell's
                    .environment(\.swiftlyToastLook, MusicPartsA.toastLook)
                    .accessibilityIdentifier(note.id)
                    .id(note.id + note.text)
                    .transition(.opacity)
            }
        }
        .animation(Motion.noticeEase, value: note.map { $0.id + $0.text })
        .onChange(of: now?.problem) { read = false }
    }
}
