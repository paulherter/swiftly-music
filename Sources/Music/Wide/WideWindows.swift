import SwiftlyDesign
import SwiftlyMusicCore
import SwiftUI

/// Darkness behind a window; a click on it closes the window.
struct WideShade: View {
    let close: () -> Void

    var body: some View {
        SwiftlyTokens.Colors.surfaceOverlay.color
            .ignoresSafeArea()
            .contentShape(Rectangle())
            .onTapGesture(perform: close)
            .accessibilityHidden(true)
    }
}

/// **"Zu Playlist hinzufügen" as a window over the page**: "Neue Playlist" first, then the playlists one may change. It draws what
/// `PlaylistEditModel` says, like the phone's sheet; "Schon in der Playlist" is a question in the middle.
struct WidePlaylistPicker: View {
    let model: PlaylistEditModel

    private struct Choices {
        let title: String
        /// `nil` while the core loads the playlists.
        var newLabel: String?
        var rows: [PickerRow] = []
    }

    private var choices: Choices? {
        switch model.view.screen {
        // The window comes with the click, not with the server's answer.
        case .loading: Choices(title: String(localized: "Zu Playlist hinzufügen"))
        case .picker(let title, let newLabel, let rows): Choices(title: title, newLabel: newLabel, rows: rows)
        default: nil
        }
    }

    var body: some View {
        let asksName = WideNameState.shared.question != nil
        GeometryReader { box in
            ZStack {
                if let choices, !asksName {
                    WideShade { model.close() }.transition(.opacity)
                    window(choices, most: box.size.height - WideMetric.pickerAir)
                        .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: WideMetric.desktop ? .center : .top)
                        .padding(.top, WideMetric.desktop ? 0 : box.size.height * WideMetric.pickerDrop)
                        .transition(.opacity)
                }
                if case .alreadyIn(let id, let title, let message, let addLabel) = model.view.screen {
                    SwiftlyAskDialog(title: Text(verbatim: title), text: Text(verbatim: message), cancel: Text("Abbrechen"), confirm: Text(verbatim: addLabel),
                                     look: .app, buttons: .app(), onCancel: { model.close() }, onConfirm: { model.addAnyway(id) })
                        .swiftlyEscapeLayer { model.close() }
                        .transition(.opacity)
                }
            }
        }
        .animation(Motion.noticeEase, value: stage(asksName))
        // A name is asked for in the wide layout's own window; the one who asked hears of a way back too.
        .onChange(of: model.prompt?.id) {
            guard let prompt = model.prompt else { return }
            model.prompt = nil
            WideNameState.shared.ask(title: prompt.title, button: prompt.button, initial: prompt.initial, submit: prompt.submit, cancel: prompt.cancel)
        }
    }

    /// What stands now, so only a change of window moves.
    private func stage(_ asksName: Bool) -> Int {
        if case .alreadyIn = model.view.screen { return 2 }
        return choices != nil && !asksName ? 1 : 0
    }

    private func window(_ choices: Choices, most: CGFloat) -> some View {
        VStack(alignment: .leading, spacing: 0) {
            HStack(spacing: SwiftlyTokens.Spacing.sm) {
                Text(verbatim: choices.title)
                    .growing(SwiftlyTokens.TypeScale.headingState.size, .bold)
                    .foregroundStyle(Theme.font)
                    .lineLimit(1)
                    .accessibilityAddTraits(.isHeader)
                Spacer(minLength: 0)
                Button { model.close() } label: {
                    Image(icon: "xmark", size: 18)   // token-lint: allow close glyph of a window
                        .font(.app(size: 18))        // token-lint: allow close glyph of a window
                        .foregroundStyle(Theme.font)
                        .frame(width: SwiftlyTokens.Size.controlHeight, height: SwiftlyTokens.Size.controlHeight)
                        .contentShape(Rectangle())
                }
                .buttonStyle(Theme.PressButton())
                .accessibilityLabel(Text("Schließen"))
            }
            .padding(.leading, SwiftlyTokens.Spacing.xl)
            .padding(.trailing, SwiftlyTokens.Spacing.md)
            .padding(.top, SwiftlyTokens.Spacing.md)
            .padding(.bottom, SwiftlyTokens.Spacing.sm)
            ScrollView {
                WideWait(waits: choices.newLabel == nil) { rows(choices) } shapes: { shapes }
                    .padding(.horizontal, SwiftlyTokens.Spacing.md)
                    .padding(.bottom, SwiftlyTokens.Spacing.md)
            }
            .scrollBounceBehavior(.basedOnSize)
        }
        .frame(width: WideMetric.picker.width, height: min(WideMetric.picker.height, most))
        .background(SwiftlyTokens.Colors.surfaceControl.color)
        .clipShape(RoundedRectangle(cornerRadius: WideMetric.windowCorner, style: .continuous))
        .contentShape(Rectangle())
        .onTapGesture {}   // between the rows a click stays in the window
        .swiftlyEscapeLayer { model.close() }
        .accessibilityElement(children: .contain)
        .accessibilityAddTraits(.isModal)
        .accessibilityAction(.escape) { model.close() }
        .accessibilityIdentifier("playlist-picker")
    }

    private func rows(_ choices: Choices) -> some View {
        LazyVStack(spacing: 0) {
            if choices.newLabel != nil, let remove = MusicPlusPick.shared.remove {
                WideWindowRow(title: String(localized: "Lieblingssongs"), line: nil, open: { model.close(); remove() }) {
                    Image(icon: "checkmark", size: WideMetric.toolGlyph)
                        .font(.app(size: WideMetric.toolGlyph))
                        .foregroundStyle(Theme.accent)
                        .frame(width: WideMetric.songCover, height: WideMetric.songCover)
                        .background(SwiftlyTokens.Colors.surfacePressed.color)
                }
                .accessibilityHint(Text("Aus Lieblingssongs entfernen"))
            }
            if let label = choices.newLabel {
                WideWindowRow(title: label, line: nil, open: {
                    model.ask(title: label, button: String(localized: "Anlegen")) { model.create(name: $0) } cancel: { model.close() }
                }) {
                    Image(icon: "plus", size: WideMetric.toolGlyph)
                        .font(.app(size: WideMetric.toolGlyph))
                        .foregroundStyle(Theme.font)
                        .frame(width: WideMetric.songCover, height: WideMetric.songCover)
                        .background(SwiftlyTokens.Colors.surfacePressed.color)
                }
                .accessibilityIdentifier("playlist-new")
            }
            ForEach(choices.rows, id: \.id) { row in
                WideWindowRow(title: row.name, line: row.line, open: { model.addTo(row.id) }) {
                    CoverImage(urls: row.cover, tintKey: nil, side: WideMetric.songCover)
                }
            }
        }
    }

    private var shapes: some View {
        VStack(spacing: 0) {
            ForEach(0 ..< 6, id: \.self) { _ in   // token-lint: allow a window of rows
                HStack(spacing: SwiftlyTokens.Spacing.md) {
                    SwiftlySkeleton(corner: SwiftlyTokens.Radius.thumb, fill: SwiftlyTokens.Colors.surfacePressed.color)
                        .frame(width: WideMetric.songCover, height: WideMetric.songCover)
                    SwiftlySkeletonBar(width: 160, height: 14, fill: SwiftlyTokens.Colors.surfacePressed.color)   // token-lint: allow placeholder of a name
                    Spacer(minLength: 0)
                }
                .padding(.horizontal, SwiftlyTokens.Spacing.md)
                .frame(height: WideMetric.pickerRow)
            }
        }
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(Text("Lädt"))
    }
}

/// A row of a window: a small picture, a name, a quiet line. The one under the pointer is lit.
private struct WideWindowRow<Art: View>: View {
    let title: String
    let line: String?
    let open: () -> Void
    @ViewBuilder let art: () -> Art
    @State private var hovers = false

    var body: some View {
        Button(action: open) {
            HStack(spacing: SwiftlyTokens.Spacing.md) {
                art()
                    .clipShape(RoundedRectangle(cornerRadius: SwiftlyTokens.Radius.thumb, style: .continuous))
                    .accessibilityHidden(true)
                VStack(alignment: .leading, spacing: 2) {   // token-lint: allow title to line, as the media row
                    Text(verbatim: title).growing(Theme.listTitleStep).foregroundStyle(Theme.font)
                    if let line { Text(verbatim: line).growing(Theme.captionDefaultStep).foregroundStyle(Theme.fontQuiet) }
                }
                .lineLimit(1)
                .frame(maxWidth: .infinity, alignment: .leading)
            }
            .padding(.horizontal, SwiftlyTokens.Spacing.md)
            .frame(minHeight: WideMetric.pickerRow)
            .background(SwiftlyTokens.Colors.surfaceSelected.color.opacity(hovers ? 1 : 0),
                        in: RoundedRectangle(cornerRadius: SwiftlyCorner.control, style: .continuous))
            .contentShape(Rectangle())
        }
        .buttonStyle(Theme.PressButton(.wide))
        .modifier(WideHover(on: $hovers))
        .accessibilityElement(children: .combine)
    }
}
