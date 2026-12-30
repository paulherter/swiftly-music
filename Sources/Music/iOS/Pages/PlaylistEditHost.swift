import SwiftUI
import SwiftlyDesign
import SwiftlyMusicCore

/// **Everything of playlist editing that stands above the pages**: the sheet "Zu Playlist hinzufügen" (Neue Playlist first,
/// then the playlists you may change), the name question as a page of the same sheet, the delete question in the middle, and the
/// short note after a change. It draws what `PlaylistEditModel` says; the core decides every step and word.
/// Attached once in the root, always in the tree.
struct PlaylistEditHost: View {
    let model: PlaylistEditModel
    /// iPad and Mac: the list is a window over the page, names are asked in the shell's own window, notes stand over the player.
    @Environment(\.wide) private var wide

    /// The one sheet. Its pages change in place (one id), and the last one stays while it slides out.
    private struct Place: Identifiable {
        enum Page {
            /// `list` is nil while the core loads the playlists.
            case picker(title: String, list: PlaylistPickPage.Choices?)
            /// `nested`: asked from the list, so the way back leads there.
            case name(PlaylistEditModel.Prompt, nested: Bool)
        }

        let id = "playlist-edit"
        let page: Page
    }

    private var picker: Place.Page? {
        switch model.view.screen {
        // The sheet comes with the tap, not with the server's answer; the title is the one the core sends with the list.
        case .loading: .picker(title: String(localized: "Zu Playlist hinzufügen"), list: nil)
        case .picker(let title, let newLabel, let rows): .picker(title: title, list: PlaylistPickPage.Choices(newLabel: newLabel, rows: rows))
        default: nil
        }
    }

    private var place: Place? {
        if wide { return nil }
        if let prompt = model.prompt { return Place(page: .name(prompt, nested: picker != nil)) }
        return picker.map(Place.init(page:))
    }

    var body: some View {
        Color.clear
            .allowsHitTesting(false)
            .swiftlySystemSheet(item: Binding(get: { place }, set: { if $0 == nil { closePlace() } })) { place in
                page(place.page)
                    .environment(\.placeClose, PlaceClose { closePlace() })
                    .dynamicTypeSize(...DynamicTypeSize.accessibility1)
                    .preferredColorScheme(.dark)
                    .presentationDetents([.large])
                    .presentationBackground(Theme.reason)
                    .presentationCornerRadius(Theme.cornerSheet)
            }
            .overlay { ActionSheetHost() }
            .overlay { deleteQuestion }
            .overlay(alignment: .top) { if !wide { ToastView(model: model) } }
            #if SWIFTLY_MUSIC_WIDE
            .overlay { if wide { WidePlaylistPicker(model: model) } }
            #endif
            .task { await model.observe() }
            .onChange(of: model.view.screen) { _, screen in
                switch screen {
                case .loading, .picker: break
                default: MusicPlusPick.shared.over()
                }
                // Felt together with the note that says how it went.
                switch screen {
                case .done: SwiftlyHaptics.success()
                case .offline, .failed: SwiftlyHaptics.error()
                default: break
                }
                switch screen {
                case .done(let message), .offline(let message), .failed(let message):
                    model.show(message)
                    model.close()
                case .alreadyIn where wide: break   // the wide layout asks in the middle
                case .alreadyIn(let id, _, let message, let addLabel):
                    ask(message, addLabel) { model.addAnyway(id) } cancel: { model.close() }
                default: break
                }
            }
    }

    /// "„Name“ löschen?": the Player's question in the middle of the dimmed page (template `Playlist_löschen.png`), from the
    /// library's long press as from the playlist's own menu.
    private var deleteQuestion: some View {
        ZStack {
            if case .confirmDelete(_, let title, let message, let actionLabel) = model.view.screen {
                question(title, message, actionLabel) { model.confirmDelete() } cancel: { model.close() }
            } else if let asked = model.confirmation {
                question(asked.title, asked.message, asked.actionLabel) { model.confirmation = nil; asked.run() } cancel: { model.confirmation = nil; asked.cancel() }
            }
        }
        .animation(Motion.noticeEase, value: asks)
    }

    private var asks: Bool {
        if case .confirmDelete = model.view.screen { true } else { model.confirmation != nil }
    }

    private func question(_ title: String, _ message: String, _ label: String, run: @escaping () -> Void, cancel: @escaping () -> Void) -> some View {
        SwiftlyAskDialog(title: Text(verbatim: title), text: message.isEmpty ? nil : Text(verbatim: message), cancel: Text("Abbrechen"),
                         confirm: Text(verbatim: label), look: .app, buttons: .app(), onCancel: cancel, onConfirm: run)
            .transition(.opacity)
    }

    @ViewBuilder
    private func page(_ page: Place.Page) -> some View {
        switch page {
        case .picker(let title, let list):
            PlaylistPickPage(title: title, list: list, back: closePlace, liked: MusicPlusPick.shared.remove.map { remove in { closePlace(); remove() } }, choose: { model.addTo($0) }, new: { label in
                model.ask(title: label, button: String(localized: "Anlegen")) { model.create(name: $0) } cancel: { model.close() }
            })
        case .name(let prompt, let nested):
            PlaylistNamePage(prompt: prompt, waits: !nested, back: { if nested { model.prompt = nil } else { closePlace() } }) { text in
                model.prompt = nil
                prompt.submit(text)
            }
            .id(prompt.id)
        }
    }

    /// The X, a swipe down, the way back of the first page: nothing changes.
    private func closePlace() {
        if let prompt = model.prompt {
            model.prompt = nil
            prompt.cancel()
        }
        if picker != nil { model.close() }
    }

    /// The question from below. The sheet closes before its row runs, so "cancelled" waits a turn to see whether one did.
    private func ask(_ title: String, _ label: String, run: @escaping @MainActor () -> Void,
                     cancel: @escaping @MainActor () -> Void) {
        let answer = Answer()
        ActionSheetState.shared.open(ActionSheetRequest(title: title, actions: [
            SwiftlySheetAction(symbol: "plus", title: Text(verbatim: label)) { answer.given = true; run() },
        ], onClose: { Task { @MainActor in if !answer.given { cancel() } } }))
    }

    @MainActor private final class Answer { var given = false }
}

/// "Zu Playlist hinzufügen": Neue Playlist, then the playlists that may be changed; placeholder rows until they are there.
private struct PlaylistPickPage: View {
    struct Choices {
        let newLabel: String
        let rows: [PickerRow]
    }

    let title: String
    let list: Choices?
    let back: () -> Void
    /// Opened by the tick of a song in Lieblingssongs: takes it out.
    let liked: (() -> Void)?
    let choose: (String) -> Void
    /// Gets the row's own words, the title of the name question.
    let new: (String) -> Void

    var body: some View {
        ScrollView {
            // One over the other, so the placeholder fades out under the rows.
            ZStack(alignment: .top) {
                if let list { choices(list).transition(.opacity) } else { RowsPlaceholder().transition(.opacity) }
            }
            .animation(Theme.reveal, value: list == nil)
            .padding(.bottom, SwiftlyTokens.Spacing.xl)
        }
        .scrollIndicators(.hidden)
        .fadingUnderSubpageHeader(title: title, back: back)
        .background { Theme.reason.ignoresSafeArea() }
    }

    private func choices(_ list: Choices) -> some View {
        LazyVStack(alignment: .leading, spacing: 0) {
            if let liked {
                Button(action: liked) {
                    EntityLine(title: String(localized: "Lieblingssongs"), line: nil) {
                        Image(icon: "checkmark", size: SwiftlyPartsTheme.iconGlyph)
                            .font(Theme.glyphTile)
                            .foregroundStyle(Theme.accent)
                            .frame(width: LibraryMetric.entityCover, height: LibraryMetric.entityCover)
                            .background(Theme.area, in: RoundedRectangle(cornerRadius: Theme.cornerSmall, style: .continuous))
                    }
                }
                .buttonStyle(Theme.PressRow())
                .accessibilityHint(Text("Aus Lieblingssongs entfernen"))
            }
            Button { new(list.newLabel) } label: {
                EntityLine(title: list.newLabel, line: nil) {
                    Image(icon: "plus", size: SwiftlyPartsTheme.iconGlyph)
                        .font(Theme.glyphTile)
                        .foregroundStyle(Theme.font)
                        .frame(width: LibraryMetric.entityCover, height: LibraryMetric.entityCover)
                        .background(Theme.area, in: RoundedRectangle(cornerRadius: Theme.cornerSmall, style: .continuous))
                }
            }
            .buttonStyle(Theme.PressRow())
            .accessibilityIdentifier("playlist-new")
            ForEach(list.rows, id: \.id) { row in
                Button { choose(row.id) } label: {
                    EntityLine(title: row.name, line: row.line) {
                        CoverImage(urls: row.cover, tintKey: nil, side: LibraryMetric.entityCover)
                            .clipShape(RoundedRectangle(cornerRadius: Theme.cornerSmall, style: .continuous))
                    }
                }
                .buttonStyle(Theme.PressRow())
            }
        }
    }
}

/// "Neue Playlist" or a new name for one: the field, already written in, and the one button.
private struct PlaylistNamePage: View {
    let prompt: PlaylistEditModel.Prompt
    /// The sheet is still rising with this page (not when it was asked from the list that stands already).
    let waits: Bool
    let back: () -> Void
    let submit: (String) -> Void
    @State private var name = ""
    @FocusState private var focused: Bool

    private var text: String { name.trimmingCharacters(in: .whitespacesAndNewlines) }

    var body: some View {
        ScrollView {
            VStack(spacing: SwiftlyTokens.Spacing.page) {
                SwiftlyField(text: $name, placeholder: Text("Name"), focused: Binding(get: { focused }, set: { focused = $0 }),
                             capitalization: .sentences, submitLabel: .done, onSubmit: send)
                    .musicParts()
                    .accessibilityIdentifier("name-prompt-field")
                Button(prompt.button, action: send)
                    .buttonStyle(.primary())
                    .disabled(text.isEmpty)
                    .accessibilityIdentifier("name-prompt-button")
            }
            .padding(.horizontal, Theme.edgeSpacing)
        }
        .scrollIndicators(.hidden)
        .fadingUnderSubpageHeader(title: prompt.title, back: back)
        .background { Theme.reason.ignoresSafeArea() }
        .onAppear { name = prompt.initial }
        .task {
            // The keyboard comes once the page stands, not while the sheet is still rising.
            if waits { guard (try? await Task.sleep(for: .milliseconds(350))) != nil else { return } }
            focused = true
        }
    }

    private func send() {
        if !text.isEmpty { submit(text) }
    }
}

/// The short note under the top edge (after a change, after a swipe-remove): the shared toast with, when the model
/// gives one, a quiet button ("Rückgängig"). It goes away by itself; the button runs the action and closes it.
private struct ToastView: View {
    let model: PlaylistEditModel

    var body: some View {
        // Not a Group: an animation on a Group leaves together with its only child, and the note was gone in one frame.
        ZStack(alignment: .top) {
            if let toast = model.toast {
                SwiftlyToast(text: toast.message, placement: .top,
                             action: toast.actionLabel.map { label in
                                 SwiftlyToastAction(label: Text(verbatim: label)) { model.runToastAction() }
                             },
                             close: { model.dismissToast(toast.id) })
                    .environment(\.swiftlyToastLook, MusicPartsA.toastLook)
                    // With a button and a long title it is as wide as the page: clear of the back button.
                    .padding(.top, toast.actionLabel == nil ? 0 : SwiftlyTokens.Spacing.md)
                    .id(toast.id)
                    .transition(Motion.notice)
            }
        }
        .animation(Motion.noticeEase, value: model.toast)
    }
}
