import SwiftUI
import SwiftlyDesign
import SwiftlyMusicCore

/// **"Wer hört?"**: the people the server lists, in the Player's round faces, and "Andere Person" for a name of one's own.
struct SignInPeoplePage: View {
    let view: SignInView
    let back: () -> Void
    let choose: (String) -> Void
    let other: () -> Void
    let quickConnect: () -> Void
    @Environment(\.signInColumn) private var column

    var body: some View {
        SignInForm(back: back) {
            SignInSlot { if let service = view.service { ServiceMark(service: service) } }
            SwiftlyLoginTitle(title: column?.knownServer == true ? String(localized: "Wer kommt dazu?") : view.peopleTitle, look: .app).padding(.top, SwiftlyTokens.Spacing.blockGap)
            SwiftlySwitcher(.screen,
                            people: view.people.map { SwiftlySwitcherPerson(id: $0.id, name: $0.name, image: $0.imageUrl.flatMap(URL.init(string:))) },
                            other: (title: "Andere Person", glyph: Image(icon: "plus", size: 26), action: other),   // token-lint: allow the Player's glyph
                            accent: Theme.accent, line: Theme.line, pick: choose)
                .appParts()
                .padding(.top, SwiftlyTokens.Spacing.cardGap)
            if let label = view.quickConnectLabel {
                SignInLink(title: Text(verbatim: label), accent: true, action: quickConnect).padding(.top, SwiftlyTokens.Spacing.xl)
            }
        } dock: {
            EmptyView()
        }
        .disabled(view.busy)
    }
}

/// **Quick Connect**: the code, where to type it, how long it still counts; after it ran out, a new one.
struct SignInCodePage: View {
    let quick: QuickConnectView
    /// Back to name and password.
    let back: () -> Void
    let again: () -> Void
    /// The code that has run out stays, dimmed; the core no longer hands it over.
    @State private var last: String?
    /// How much of its time was left when it was last seen: near zero it ran out, else something else went wrong.
    @State private var rest: Float = 1
    @Environment(\.horizontalSizeClass) private var sizeClass
    private var wide: Bool { SignInWide.on(sizeClass) }

    private var expired: Bool { quick.error != nil && last != nil && rest < 0.02 }   // token-lint: allow under six seconds of five minutes

    private var title: String {
        if expired { return String(localized: "Code abgelaufen") }
        return quick.error == nil ? String(localized: "Dein Code") : String(localized: "Hat nicht geklappt")
    }

    var body: some View {
        SignInForm(title: "Quick Connect", glow: .bright, back: back, centred: true) {
            SwiftlyLoginTitle(title: title, line: quick.error ?? quick.hint, look: .app)
            if quick.error == nil || last != nil {
                SwiftlyCode(Array(quick.code ?? last ?? ""), slots: 6, split: 3, dimmed: quick.error != nil, look: .app)
                    .accessibilityIdentifier("login-code")
                    .fixedSize(horizontal: false, vertical: true)
                    .padding(.top, SwiftlyTokens.Spacing.cardGap)
            }
            SwiftlyLoginText(quick.waitLine, role: .hint, look: .app).padding(.top, SwiftlyTokens.Spacing.blockGap)
            if let code = quick.code, wide {
                SignInLink(title: Text("Code kopieren")) { UIPasteboard.general.string = code }
                    .padding(.top, SwiftlyTokens.Spacing.sm)
            } else if let code = quick.code {
                Button { UIPasteboard.general.string = code } label: {
                    HStack(spacing: SwiftlyTokens.Spacing.sm) {
                        Image(icon: "doc.on.doc", size: 18).accessibilityHidden(true)   // token-lint: allow the Player's glyph
                        Text("Code kopieren")
                    }
                }
                .buttonStyle(.secondary())
                .padding(.top, SwiftlyTokens.Spacing.cardGap)
            }
            if let label = quick.newCodeLabel {
                Button(action: again) { Text(verbatim: label) }
                    .buttonStyle(.primary())
                    .padding(.top, SwiftlyTokens.Spacing.cardGap)
            }
        } dock: {
            SignInLink(title: Text(verbatim: quick.passwordLabel), action: back)
        }
        .onChange(of: quick.code, initial: true) { _, code in if let code { last = code } }
        .onChange(of: quick.left, initial: true) { _, left in if let left { rest = left } }
    }
}
