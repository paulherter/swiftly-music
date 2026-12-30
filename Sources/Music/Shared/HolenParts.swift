import SwiftUI
#if !os(tvOS)
#if os(iOS)
import UIKit
#else
import AppKit
#endif
import enum JellyfinKit.OwnHeaders   // with it the guarded picture requests
#endif
import SwiftlyDesign
import SwiftlyMusicCore
#if !os(tvOS)

// **Holen parts** (asking a Swiftly Engine for music). Every screen that shows "not in your library" draws it with these:
// the ring, the big button, the row, the words of a state. The state of an item is read from `MusicSession.requests` by its
// key. Without an Engine that takes requests (`requests.isOn == false`) none of these is drawn.

/// Where a part is drawn. Same part, same words and states; only sizes and input differ (phone: touch, 44 pt hit;
/// desktop: pointer, 36 pt hit).
enum HolenMode {
    case phone, desktop

    static var platform: HolenMode {
        #if os(iOS)
        .phone
        #else
        .desktop
        #endif
    }
}

/// Phone-only type steps (Dynamic Type, glyph tokens); the Mac has neither, it keeps its fixed sizes.
private enum HolenGlyph { case inline, badge, action, control }

private extension View {
    @ViewBuilder func holenGlyph(_ kind: HolenGlyph) -> some View {
        #if os(iOS)
        switch kind {
        case .inline: font(Theme.glyphInline)
        case .badge: font(Theme.glyphBadge)
        case .action: font(Theme.glyphAction)
        case .control: font(Theme.glyphControl)
        }
        #else
        self
        #endif
    }

    /// The check in the finished ring grows with Dynamic Type on the phone.
    @ViewBuilder func holenCheckGrow() -> some View {
        #if os(iOS)
        growing(Theme.labelPillStep)
        #else
        self
        #endif
    }

    /// The small lines under the big button.
    @ViewBuilder func holenNote() -> some View {
        #if os(iOS)
        growing(Theme.smallStep)
        #else
        font(.swiftly(SwiftlyTokens.TypeScale.captionDefault))
        #endif
    }

    /// Pointer cursor on the desktop; the phone has none.
    @ViewBuilder func holenPointer() -> some View {
        #if os(macOS)
        pointerStyle(.link)
        #else
        self
        #endif
    }
}

/// The colour a state's words take (draft 9 `holen-zustaende`: accent while it comes in, warning while it waits for an
/// admin, error when it failed, quiet otherwise).
enum HolenTone {
    case quiet, accent, warning, error

    var colour: Color {
        switch self {
        case .quiet: Theme.fontQuiet
        case .accent: Theme.accent
        case .warning: Theme.originalWarning
        case .error: Theme.error
        }
    }
}

/// The words of a state (second line of a row), all of them from the core.
@MainActor
enum HolenWords {
    /// Nothing for an item that was not asked for: the row then shows its own line.
    static func line(for key: String, in requests: RequestsModel) -> (text: String, tone: HolenTone)? {
        guard let item = requests.item(key), item.status != .idle else { return nil }
        return ([item.label, item.detail].compactMap { $0 }.joined(separator: " · "), tone(item.status))
    }

    static func tone(_ status: RequestStatus) -> HolenTone {
        switch status {
        case .idle, .sending, .approved: .quiet
        case .pending, .askedByOther, .quotaReached: .warning
        case .processing, .partiallyAvailable, .available: .accent
        case .declined, .failed: .error
        }
    }

    /// What a tap on the ring does, else where the item stands.
    static func label(for key: String, in requests: RequestsModel) -> String {
        guard let item = requests.item(key), item.status != .idle else { return requests.part.requestLabel }
        return item.canRequest ? String(localized: "Nochmal versuchen") : item.label
    }

    /// The quiet line of the library's row "Meine Anfragen": how many of the account's own requests are open, wait and
    /// failed (what the page behind it lists); `nil` when none does.
    static func summary(_ part: RequestsPart) -> String? {
        guard case .loaded(let mine, _) = part.lists else { return nil }
        var open = 0, asking = 0, failed = 0
        for row in mine {
            switch row.status {
            case .sending, .approved, .processing, .partiallyAvailable: open += 1
            case .pending: asking += 1
            case .failed: failed += 1
            default: break
            }
        }
        var parts: [String] = []
        if open > 0 { parts.append(String(localized: "\(open) Titel")) }
        if asking > 0 { parts.append(String(localized: "\(asking) wartet auf Freigabe")) }
        if failed > 0 { parts.append(String(localized: "\(failed) fehlgeschlagen")) }
        return parts.isEmpty ? nil : parts.joined(separator: " · ")
    }
}

#endif

// MARK: - Following

extension View {
    /// The core asks for news of the requests as long as this view is up and `active` (a place that is shown, a list that has
    /// something to ask for).
    func followsRequests(_ active: Bool) -> some View { modifier(FollowsRequests(active: active)) }
}

extension SearchScreen {
    /// Hits from outside the library stand on the page.
    var showsOutside: Bool {
        if case .results(_, let hits) = self { !hits.outside.isEmpty } else { false }
    }
}

private struct FollowsRequests: ViewModifier {
    let active: Bool
    /// Counted once per view, whatever order the changes come in.
    @State private var following = false

    func body(content: Content) -> some View {
        content
            .onAppear { follow(active) }
            .onChange(of: active) { _, now in follow(now) }
            .onDisappear { follow(false) }
    }

    private func follow(_ now: Bool) {
        guard now != following else { return }
        following = now
        let requests = AppCore.shared.session.requests
        if now { requests.pageOpened() } else { requests.pageClosed() }
    }
}

#if !os(tvOS)
// MARK: - The ring

/// The picture of a state: arrow in a ring, an arc, the dashed clock, the check, the alert.
/// 28 pt, drawn from the Player's download ring (same stroke).
struct HolenRingFace: View {
    let status: RequestStatus

    var body: some View {
        ZStack {
            switch status {
            case .idle:
                Circle().strokeBorder(Theme.fontQuiet, lineWidth: 1.5)   // token-lint: allow ring stroke, as the Player's DownloadRing
                Image(icon: "arrow.down", size: 13)
                    .holenGlyph(.inline)
                    .foregroundStyle(Theme.font)
            case .sending:
                arc(0.2, colour: Theme.accent)
                    .modifier(Spin())
            case .pending, .askedByOther:
                Circle().strokeBorder(Theme.originalWarning, style: StrokeStyle(lineWidth: 2, dash: [3, 4]))   // token-lint: allow dashed wait ring, as the Player's
                Image(icon: "clock", size: 11)
                    .holenGlyph(.badge)
                    .foregroundStyle(Theme.originalWarning)
            case .approved:
                arc(0.2, colour: Theme.accent)
            case .processing:
                arc(1, colour: Theme.accent)
                ProgressView().controlSize(.mini).tint(Theme.accent)
            case .partiallyAvailable:
                arc(0.5, colour: Theme.accent)
            case .available:
                Circle().fill(Theme.accent)
                Image(icon: "checkmark", size: 13)
                    .holenCheckGrow()
                    .foregroundStyle(Theme.onAccent)
            case .declined, .failed, .quotaReached:
                Image(icon: "exclamationmark.circle", size: 28)
                    .holenGlyph(.action)
                    .foregroundStyle(status == .quotaReached ? Theme.originalWarning : Theme.error)
            }
        }
        .frame(width: 28, height: 28)   // token-lint: allow draft 9 ring, 44 hit
        .animation(SwiftlyMotion.animation(.standard, reduceMotion: Theme.motionReduced), value: status)
    }

    private func arc(_ share: Double, colour: Color) -> some View {
        ZStack {
            Circle().stroke(colour.opacity(0.25), lineWidth: 2)   // token-lint: allow ring track
            Circle().trim(from: 0, to: share)
                .stroke(colour, style: StrokeStyle(lineWidth: 2, lineCap: .round))
                .rotationEffect(.degrees(-90))
        }
    }

    /// The arc of a call that is on its way turns; still under Reduce Motion.
    private struct Spin: ViewModifier {
        @State private var turned = false
        func body(content: Content) -> some View {
            content
                .rotationEffect(.degrees(turned ? 360 : 0))
                .onAppear {
                    guard !Theme.motionReduced else { return }
                    withAnimation(.linear(duration: 1).repeatForever(autoreverses: false)) { turned = true }
                }
                // Off screen (a row scrolled away, a place covered) the repeating animation must not keep the render
                // loop alive: reset without animation, which also ends the repeat, so the next appear starts it again.
                .onDisappear {
                    var plain = Transaction()
                    plain.disablesAnimations = true
                    withTransaction(plain) { turned = false }
                }
        }
    }
}

private extension View {
    @ViewBuilder func holenIconGrow() -> some View {
        #if os(iOS)
        growing(Theme.bodyLargeStep)
        #else
        self
        #endif
    }

    @ViewBuilder func holenButtonFont() -> some View {
        #if os(iOS)
        font(Theme.categoryLarge)
        #else
        font(.swiftly(SwiftlyTokens.TypeScale.labelRow))
        #endif
    }

    @ViewBuilder func holenRingStyle(_ mode: HolenMode) -> some View {
        #if os(iOS)
        buttonStyle(Theme.PressButton())
        #else
        buttonStyle(.plain).holenPointer()
        #endif
    }
}

/// The ring of one item (28 pt, 44 pt hit): its tap asks for the item, or asks again after a refusal or a failure.
struct HolenRing: View {
    let key: String
    var mode: HolenMode = .platform
    private let requests = AppCore.shared.session.requests

    var body: some View {
        let hit: CGFloat = mode == .phone ? 44 : 36   // token-lint: allow hit target, desktop pointer is finer
        Button { requests.request(key) } label: {
            HolenRingFace(status: requests.status(of: key))
                .frame(width: hit, height: hit)
                .contentShape(Rectangle())
        }
        .holenRingStyle(mode)
        .disabled(!(requests.item(key)?.canRequest ?? true))
        .accessibilityLabel(Text(verbatim: HolenWords.label(for: key, in: requests)))
        .accessibilityIdentifier("holen-ring")
    }
}

#if os(iOS)
private typealias PlatformImage = UIImage
private extension UIImage {
    var holenCG: CGImage? { cgImage }
}
private extension Image { init(platform image: UIImage) { self.init(uiImage: image) } }
#else
private typealias PlatformImage = NSImage
private extension NSImage {
    var holenCG: CGImage? { cgImage(forProposedRect: nil, context: nil, hints: nil) }
}
private extension Image { init(platform image: NSImage) { self.init(nsImage: image) } }
#endif
#endif

// MARK: - The cover of an item on the server

/// The one glyph a place without a picture shows, on `Theme.area` everywhere: the bars for music (the player's missing cover),
/// a person for an artist. Both from the app's own icon set.
enum NoCover {
    static let music = "waveform"
    static let person = "person"
}

#if !os(tvOS)
/// A cover of something outside the library, lent by the Engine (it wants the bearer header the core hands out).
struct OutsideCover: View {
    let url: String?
    let side: CGFloat
    var corner: CGFloat = Theme.cornerSmall
    /// An artist shows a person where there is no photo.
    var person = false
    var mode: HolenMode = .platform
    /// The `Authorization` value the caller already holds; else the one of the signed-in Engine, for its own addresses only.
    var auth: String?
    /// Told once a picture stands (the page takes its tint from it).
    var seen: ((CGImage) -> Void)?
    @State private var image: PlatformImage?
    /// The load answered without a picture (or there is no address): only then the note glyph stands. While the picture
    /// is on its way the square stays a calm plain surface, so a cover that comes a moment later fades in, not over a glyph.
    @State private var missing = false
    private static let cache = NSCache<NSString, PlatformImage>()

    var body: some View {
        // A picture already in memory stands in the first frame, not after the load task ran.
        let image = image ?? url.flatMap { Self.cache.object(forKey: $0 as NSString) }
        ZStack {
            Theme.area
            if let image {
                Image(platform: image).resizable().scaledToFill().transition(.opacity)
            } else if missing || url == nil {
                Image(icon: person ? NoCover.person : NoCover.music, size: mode == .phone ? 20 : (side > 100 ? 44 : 18))   // token-lint: allow placeholder glyph
                    .holenGlyph(.control)
                    .foregroundStyle(Theme.fontVeryQuiet)
            }
        }
        .frame(width: side, height: side)
        .clipShape(RoundedRectangle(cornerRadius: corner, style: .continuous))
        .overlay { RoundedRectangle(cornerRadius: corner, style: .continuous).strokeBorder(Color.white.opacity(0.08), lineWidth: 0.5) }   // token-lint: allow cover edge
        .animation(SwiftlyMotion.animation(.standard, reduceMotion: Theme.motionReduced), value: image == nil)
        .task(id: url) { await load() }
        .accessibilityHidden(true)
    }

    private func load() async {
        guard let url else { image = nil; return }
        missing = false
        guard let decoded = await Self.fetch(url, auth: auth) else { missing = !Task.isCancelled; return }
        image = decoded
        if let cg = decoded.holenCG { seen?(cg) }
    }

    /// The cover in the memory the tiles read first, loaded if it is not there yet.
    fileprivate static func fetch(_ url: String, auth: String?) async -> PlatformImage? {
        await load(url, auth: auth)
    }

    /// Loads a cover into the tiles' memory ahead of time; true once the picture stands there.
    @discardableResult
    static func warm(_ url: String, auth: String?) async -> Bool { await load(url, auth: auth) != nil }

    private static func load(_ url: String, auth: String?) async -> PlatformImage? {
        if let hit = cache.object(forKey: url as NSString) { return hit }
        guard let address = URL(string: url), var request = try? await URLRequest.settled(address) else { return nil }
        if let auth = auth ?? AppCore.shared.session.requests.imageAuth(for: url) {
            request.setValue(auth, forHTTPHeaderField: "Authorization")
        }
        guard let (data, response) = try? await URLSession.shared.guardedData(for: request),
              (response as? HTTPURLResponse)?.statusCode == 200, let decoded = PlatformImage(data: data) else { return nil }
        cache.setObject(decoded, forKey: url as NSString)
        return decoded
    }
}


// MARK: - The big button

/// The big button where Abspielen stands on a page of something outside the library (draft 9 `holen-zustaende`).
/// White "Album holen"; once it was asked for the label says where it stands. In the library it is "Abspielen".
struct HolenButton: View {
    let key: String
    /// The item's id in the library, once it is there.
    let libraryId: String?
    /// Opens the library page.
    let openLibrary: (String) -> Void
    var mode: HolenMode = .platform
    private let requests = AppCore.shared.session.requests

    var body: some View {
        let item = requests.item(key)
        let status = item?.status ?? .idle
        VStack(spacing: 8) {   // token-lint: allow button to its note
            Button {
                if let libraryId { openLibrary(libraryId) } else { requests.request(key) }
            } label: { label(item, status) }
                .buttonStyle(HolenButtonStyle(filled: libraryId != nil || status == .idle, mode: mode))
                .holenPointer()
                .disabled(libraryId == nil && !(item?.canRequest ?? true))
                .accessibilityIdentifier("holen-button")
            if let note = note(item, status) {
                Text(verbatim: note.text)
                    .holenNote()
                    .foregroundStyle(mode == .phone ? Theme.fontQuiet : note.tone.colour)
                    .multilineTextAlignment(.center)
            }
        }
        .padding(.horizontal, mode == .phone ? Theme.edgeSpacing : 0)
        .frame(maxWidth: mode == .phone ? nil : .infinity)
        .animation(SwiftlyMotion.animation(.standard, reduceMotion: Theme.motionReduced), value: status)
    }

    @ViewBuilder
    private func label(_ item: RequestItemState?, _ status: RequestStatus) -> some View {
        if libraryId != nil {
            face("play.fill", String(localized: "Abspielen (Musik)"))
        } else if let item, status != .idle {
            if item.canRequest {
                face("arrow.clockwise", String(localized: "Nochmal versuchen"))
            } else if status == .processing {
                HStack(spacing: 9) {   // token-lint: allow draft 7 button icon gap
                    ProgressView().controlSize(.small).tint(Theme.font)
                    Text(verbatim: item.label).lineLimit(1).minimumScaleFactor(0.8)
                }
            } else {
                face(status == .available ? "checkmark" : "clock", item.label)
            }
        } else {
            face("arrow.down", key.hasPrefix("album:") ? String(localized: "Album holen") : requests.part.requestLabel)
        }
    }

    private func face(_ icon: String, _ text: String) -> some View {
        HStack(spacing: mode == .phone ? 9 : SwiftlyTokens.Spacing.sm) {   // token-lint: allow draft 7 button icon gap
            Image(icon: icon, size: 17).holenIconGrow()
            Text(verbatim: text).lineLimit(1).minimumScaleFactor(mode == .phone ? 0.8 : 1)
        }
    }

    /// Where the album goes, else the reason; on "Nochmal versuchen" also what went wrong.
    private func note(_ item: RequestItemState?, _ status: RequestStatus) -> (text: String, tone: HolenTone)? {
        if let item, status != .idle {
            let words = [item.canRequest || libraryId != nil ? item.label : nil, item.detail].compactMap { $0 }
            if words.isEmpty || (libraryId != nil && status == .available) { return nil }
            return (words.joined(separator: " · "), HolenWords.tone(status))
        }
        guard libraryId == nil else { return nil }
        return (String(localized: "Kommt in deine Bibliothek"), .quiet)
    }
}

/// Abspielen's shape (`music.button-radius` 16, `music.button-height` 52).
struct HolenButtonStyle: ButtonStyle {
    let filled: Bool
    var mode: HolenMode = .platform

    func makeBody(configuration: Configuration) -> some View {
        let shape = RoundedRectangle(cornerRadius: CGFloat(SwiftlyDesignTokens.Touch.musicButtonRadius), style: .circular)
        configuration.label
            .holenButtonFont()
            .foregroundStyle(filled ? Theme.onAccent : Theme.font)
            .frame(maxWidth: .infinity)
            .frame(height: CGFloat(SwiftlyDesignTokens.Touch.musicButtonHeight))
            .background {
                shape.fill(filled ? Color.white.opacity(configuration.isPressed ? 0.75 : 1)   // token-lint: allow primary fill, same as PrimaryButtonStyle
                                  : Color.white.opacity(configuration.isPressed ? 0.2 : 0.12))   // token-lint: allow onTint/fill #FFFFFF1F
            }
            .scaleEffect(configuration.isPressed && !Theme.motionReduced ? 0.97 : 1)
            .animation(mode == .phone ? Theme.pressCurve(configuration.isPressed) : nil, value: configuration.isPressed)
    }
}
#endif

extension RequestRow {
    /// What was asked for: the second line of a request on iPad, Mac and Apple TV ("Olivia Rodrigo · Album").
    var kindWord: String {
        switch kind {
        case .artist: String(localized: "Künstler")
        case .album: String(localized: "Album")
        case .single: String(localized: "Single")
        case .song: "Song"   // the same word in every language of the app
        }
    }
}
