import SwiftUI
import SwiftlyDesign
import SwiftlyMusicCore

/// **"Melde dich neu an"** on iPad and Mac: the server no longer takes the stored sign-in. Who and where stand there already, so
/// only the password is typed; what is downloaded plays on meanwhile.
struct SignInExpiredPage: View {
    @State var run: SignInAgainRun
    let back: () -> Void
    /// "Anderes Konto": the whole sign-in from the start.
    let other: () -> Void
    @State private var shake: UInt32 = 0
    @State private var jump = 0

    private var view: SignInView { run.model.view }

    var body: some View {
        ZStack {
            Theme.reason.ignoresSafeArea()
            page.transition(.opacity)
        }
        .animation(Theme.reveal, value: view.step == .quickConnect)
        .animation(Theme.reveal, value: view.step == .moved)
        .environment(\.signInService, run.account.service)
        .onAppear { run.begin() }
        .onChange(of: view.step) { run.moved() }
        .onChange(of: view.error) { _, error in
            run.moved()
            guard error != nil else { return }
            shake += 1
            jump += 1
        }
    }

    @ViewBuilder private var page: some View {
        if view.step == .quickConnect, let quick = view.quickConnect {
            SignInCodePage(quick: quick, back: run.model.cancelQuickConnect, again: run.model.startQuickConnect)
        } else if view.step == .moved {
            SignInForm(back: back) {
                SignInSlot { SignInServiceMark() }
                SwiftlyLoginTitle(title: view.title, line: view.subtitle, look: .app).padding(.top, SwiftlyTokens.Spacing.blockGap)
            } dock: {
                Button { run.model.answerMove(true) } label: { Text(verbatim: view.primaryLabel) }.buttonStyle(.primary())
                SignInLink(title: Text("Anderes Konto"), action: other)
            }
        } else {
            password
        }
    }

    private var password: some View {
        SignInForm(back: back) {
            SignInSlot {
                SwiftlyLoginAvatar(name: run.account.userName, image: run.account.imageUrl, size: 112, look: .app)   // token-lint: allow the Player's password page
            }
            SwiftlyLoginTitle(title: String(localized: "Melde dich neu an"), line: "\(run.account.userName) · \(run.account.serverName)", look: .app)
                .padding(.top, SwiftlyTokens.Spacing.blockGap)
            SwiftlyField(text: $run.password, icon: Image(icon: "lock", size: 17), placeholder: Text(verbatim: view.passwordLabel), secret: true,   // token-lint: allow the Player's field glyphs
                         eye: Image(icon: "eye", size: 17), eyeOff: Image(icon: "eye.slash", size: 17),   // token-lint: allow the Player's field glyphs
                         showLabel: Text("Passwort zeigen"), hideLabel: Text("Passwort verbergen"),
                         kind: .password, focusRequest: jump, onSubmit: run.signIn)
                .appParts()
                .disabled(run.busy)
                .signInFirstField()
                .padding(.top, SwiftlyTokens.Spacing.xl)
                .swiftlyShake(on: shake)
            SwiftlyLoginText(view.error, role: .error, look: .app)
            if let label = run.quickConnectLabel {
                SignInLink(title: Text(verbatim: label), accent: true) { run.model.startQuickConnect() }
                    .disabled(run.busy)
                    .padding(.top, SwiftlyTokens.Spacing.sm)
            }
        } dock: {
            Button(action: run.signIn) { Text("Anmelden") }
                .buttonStyle(.primary(loading: run.busy))
                .disabled(run.busy)
            SignInLink(title: Text("Anderes Konto"), action: other)
        }
    }
}
