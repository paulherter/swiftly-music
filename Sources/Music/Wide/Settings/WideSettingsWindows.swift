import JellyfinKit
import SwiftlyDesign
import SwiftUI

/// The small windows of the settings: a question before something is lost, and one of the server's own headers.
@MainActor
@Observable
final class WideSettingsQuestions {
    static let shared = WideSettingsQuestions()

    struct Confirm: Identifiable {
        let id = UUID()
        let title: String
        let text: String
        let button: String
        let action: @MainActor () -> Void
    }

    struct Header: Identifiable {
        let id = UUID()
        /// The header that is changed; `nil`: a new one.
        let name: String?
        /// Name and value; `nil` keeps the stored value.
        let save: @MainActor (String, String?) -> Void
        let remove: (@MainActor () -> Void)?
    }

    var confirm: Confirm?
    var header: Header?

    func askSignOut() {
        let session = AppCore.shared.session
        guard let active = session.accounts.rows.first(where: \.active) else { return }
        // What the core does (`MusicCore::sign_out`): the saved queue goes, the files stay.
        confirm = Confirm(title: String(localized: "Von \(active.serverName) abmelden?"),
                          text: String(localized: "Geladene Musik bleibt auf dem Gerät. Die Warteschlange geht verloren."),
                          button: String(localized: "Abmelden")) { session.signOut(account: active.key) }
    }

    func close() {
        confirm = nil
        header = nil
    }
}

/// Lies over both columns, so the whole settings darken.
struct WideSettingsWindows: View {
    private let questions = WideSettingsQuestions.shared

    var body: some View {
        ZStack {
            WideWindowLayer(question: questions.confirm, centred: true, close: { questions.confirm = nil }) { question in
                WideConfirmWindow(question: question) { questions.confirm = nil }
            }
            WideWindowLayer(question: questions.header, close: { questions.header = nil }) { question in
                WideHeaderWindow(question: question) { questions.header = nil }
            }
        }
    }
}

private struct WideConfirmWindow: View {
    let question: WideSettingsQuestions.Confirm
    let close: () -> Void

    var body: some View {
        VStack(spacing: SwiftlyTokens.Spacing.sm) {
            Text(verbatim: question.title)
                .growing(SwiftlyTokens.TypeScale.headingCategory.size, .semibold)
                .foregroundStyle(Theme.font)
                .accessibilityAddTraits(.isHeader)
            Text(verbatim: question.text)
                .growing(SwiftlyTokens.TypeScale.captionDefault.size)
                .foregroundStyle(Theme.fontQuiet)
            Spacer(minLength: SwiftlyTokens.Spacing.lg)
            HStack(spacing: SwiftlyTokens.Spacing.md) {
                Button(action: close) { Text("Abbrechen") }
                    .buttonStyle(.secondary(size: .regular))
                Button {
                    close()
                    question.action()
                } label: { Text(verbatim: question.button) }
                    .buttonStyle(.primary(size: .regular))
            }
        }
        .multilineTextAlignment(.center)
        .fixedSize(horizontal: false, vertical: true)
        .wideWindow(width: WideMetric.confirmWidth, height: WideMetric.confirmHeight, close: close)
    }
}

/// Name and value of one header. A stored value is never shown again: it can only be replaced or removed.
private struct WideHeaderWindow: View {
    let question: WideSettingsQuestions.Header
    let close: () -> Void
    @State private var name: String
    @State private var value = ""
    @State private var nameFocused = false
    @State private var valueFocused = false

    init(question: WideSettingsQuestions.Header, close: @escaping () -> Void) {
        self.question = question
        self.close = close
        _name = State(initialValue: question.name ?? "")
    }

    private var givenName: String { name.trimmingCharacters(in: .whitespacesAndNewlines) }
    private var givenValue: String { value.trimmingCharacters(in: .whitespacesAndNewlines) }
    /// Swiftly sets this one itself.
    private var locked: Bool { OwnHeaders.isLocked(name) }
    private var ready: Bool { !givenName.isEmpty && !locked && (question.name != nil || !givenValue.isEmpty) }

    var body: some View {
        VStack(alignment: .leading, spacing: SwiftlyTokens.Spacing.page) {
            Text(question.name == nil ? "Header hinzufügen" : "Eigene Header")
                .growing(SwiftlyTokens.TypeScale.headingState.size, .bold)
                .foregroundStyle(Theme.font)
                .lineLimit(1)
                .accessibilityAddTraits(.isHeader)
            VStack(alignment: .leading, spacing: SwiftlyTokens.Spacing.md) {
                SwiftlyField(text: $name, placeholder: Text("Name"), focused: $nameFocused, submitLabel: .next) { valueFocused = true }
                    .accessibilityLabel(Text("Header-Name"))
                SwiftlyField(text: $value, placeholder: question.name == nil ? Text("Wert") : Text(verbatim: WideHeadersPage.dots),
                             secret: true, reveal: false, focused: $valueFocused, submitLabel: .done, onSubmit: save)
                    .accessibilityLabel(Text("Header-Wert"))
                if locked {
                    Text("Den setzt Swiftly selbst.")
                        .font(Theme.small)
                        .foregroundStyle(Theme.warning)
                }
            }
            .musicParts()
            HStack(spacing: SwiftlyTokens.Spacing.md) {
                Button(action: close) { Text("Abbrechen") }
                    .buttonStyle(.secondary(size: .regular))
                Button(action: save) { Text("Sichern") }
                    .buttonStyle(.primary(size: .regular))
                    .disabled(!ready)
            }
            if let remove = question.remove {
                Button {
                    close()
                    remove()
                } label: { Text("Header entfernen") }
                    .buttonStyle(.quietLink(accent: false))
                    .frame(maxWidth: .infinity)
            }
        }
        .wideWindow(height: WideMetric.headerWindow, close: close)
        .onAppear { if question.name == nil { nameFocused = true } else { valueFocused = true } }
    }

    private func save() {
        guard ready else { return }
        let given = givenName, secret = givenValue
        close()
        question.save(given, secret.isEmpty ? nil : secret)
    }
}
