import SwiftlyDesign
import SwiftUI

/// The question for a few words that stands now: a new playlist, another name for one, why a request is declined.
@MainActor
@Observable
final class WideNameState {
    static let shared = WideNameState()

    struct Question: Identifiable {
        let id = UUID()
        let title: String
        let button: String
        let initial: String
        /// What the empty field says.
        var hint = String(localized: "Name")
        /// The words may be left out.
        var optional = false
        let submit: @MainActor (String) -> Void
        let cancel: @MainActor () -> Void
    }

    var question: Question?

    func ask(title: String, button: String, initial: String = "", hint: String = String(localized: "Name"), optional: Bool = false,
             submit: @escaping @MainActor (String) -> Void, cancel: @escaping @MainActor () -> Void = {}) {
        question = Question(title: title, button: button, initial: initial, hint: hint, optional: optional, submit: submit, cancel: cancel)
    }

    /// The question goes without an answer.
    func drop() {
        let gone = question
        question = nil
        gone?.cancel()
    }
}

/// **The small window that asks for a name.**
struct WideNameHost: View {
    /// The shell has one, the iPad's big player another; only the one in front asks.
    var awake = true
    private let state = WideNameState.shared

    var body: some View {
        WideWindowLayer(question: awake ? state.question : nil, close: { state.drop() }) { question in
            WideNameWindow(question: question, close: { state.drop() }, answered: { state.question = nil })
        }
    }
}

/// **A small window over the darkened app**: in the middle on the Mac; on the iPad in the upper quarter when it has fields, so
/// the keyboard never covers it. Escape and a click beside it change nothing.
struct WideWindowLayer<Question: Identifiable, Window: View>: View {
    let question: Question?
    /// A window without fields stands in the middle everywhere.
    var centred = WideMetric.desktop
    let close: () -> Void
    @ViewBuilder let window: (Question) -> Window

    var body: some View {
        GeometryReader { box in
            ZStack(alignment: centred ? .center : .top) {
                if let question {
                    WideShade(close: close).transition(.opacity)
                    window(question)
                        .id(question.id)
                        .padding(.top, centred ? 0 : box.size.height * WideMetric.windowDrop)
                        .transition(.opacity)
                }
            }
            .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: centred ? .center : .top)
        }
        .ignoresSafeArea()
        .animation(Motion.noticeEase, value: question?.id)
    }
}

extension View {
    /// The surface of a small window, and Escape.
    func wideWindow(width: CGFloat = WideMetric.window, height: CGFloat, close: @escaping () -> Void) -> some View {
        padding(SwiftlyTokens.Spacing.xl)
            .frame(width: width)
            .frame(minHeight: height)
            .fixedSize(horizontal: false, vertical: true)
            .background(SwiftlyTokens.Colors.surfaceControl.color, in: RoundedRectangle(cornerRadius: WideMetric.windowCorner, style: .continuous))
            .swiftlyEscapeLayer(close)
            .accessibilityElement(children: .contain)
            .accessibilityAddTraits(.isModal)
            .accessibilityAction(.escape, close)
    }
}

private struct WideNameWindow: View {
    let question: WideNameState.Question
    let close: () -> Void
    let answered: () -> Void
    @State private var name: String
    @State private var focused = false

    private static let height: CGFloat = 224          // token-lint: allow template: window for a name

    init(question: WideNameState.Question, close: @escaping () -> Void, answered: @escaping () -> Void) {
        self.question = question
        self.close = close
        self.answered = answered
        _name = State(initialValue: question.initial)
    }

    private var empty: Bool { text.isEmpty && !question.optional }
    private var text: String { name.trimmingCharacters(in: .whitespacesAndNewlines) }

    var body: some View {
        VStack(alignment: .leading, spacing: SwiftlyTokens.Spacing.page) {
            Text(verbatim: question.title)
                .growing(SwiftlyTokens.TypeScale.headingState.size, .bold)
                .foregroundStyle(Theme.font)
                .lineLimit(1)
                .accessibilityAddTraits(.isHeader)
            SwiftlyField(text: $name, placeholder: Text(verbatim: question.hint), focused: $focused,
                         capitalization: .sentences, submitLabel: .done, onSubmit: send)
                .musicParts()
                .accessibilityIdentifier("name-prompt-field")
            HStack(spacing: SwiftlyTokens.Spacing.md) {
                Button(action: close) { Text("Abbrechen") }
                    .buttonStyle(.secondary(size: .regular))
                Button(action: send) { Text(verbatim: question.button) }
                    .buttonStyle(.primary(size: .regular))
                    .disabled(empty)
                    .accessibilityIdentifier("name-prompt-button")
            }
        }
        .wideWindow(height: Self.height, close: close)
        .onAppear { focused = true }
    }

    private func send() {
        guard !empty else { return }
        let submit = question.submit, given = text
        answered()
        submit(given)
    }
}
