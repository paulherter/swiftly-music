import JellyfinKit
import SwiftlyDesign
import SwiftUI

/// **"Choose your look": a stand-in for Start, every look in one row, its settings, then "Use"**: the Player's looks page on
/// Apple TV (`TVLooks.swift`) with Music's icons. A look that may be worn is chosen at once; any other one is tried on while the
/// page is open, and the button leads to the support page.
struct MusicTVLooks: View {
    /// Opened from the support page: its way back there. Else the button opens that page over the looks.
    var toSupport: (() -> Void)?
    /// "Zeig mir meine Startseite" on the thank-you.
    var home: () -> Void = {}
    let close: () -> Void

    @State private var supports = false
    /// What opened the support page; the focus comes back to it.
    @State private var asked: Target = .use
    @FocusState private var focus: Target?

    private enum Target: Hashable {
        case look(String), glowChoice(String), accent(String), accentRow, use, effects
    }

    private var store: LookStore { .shared }

    /// For VoiceOver; the dots carry no text.
    static func accentName(_ accent: LookAccent) -> String {
        switch accent.id {
        case LookAccent.violet.id: String(localized: "Violett")
        case LookAccent.coral.id: String(localized: "Koralle")
        case LookAccent.gold.id: String(localized: "Gold")
        case LookAccent.emerald.id: String(localized: "Smaragd")
        default: String(localized: "Türkis")
        }
    }

    var body: some View {
        let selection = store.selection
        let look = selection.look
        let wearable = store.mayWear(selection)
        ScrollView {
            VStack(spacing: 0) {
                Text("Wähl deinen Look")
                    .font(Theme.titleLarge)
                    .foregroundStyle(Theme.font)
                    .accessibilityAddTraits(.isHeader)

                mock
                    .padding(.top, SwiftlyTokens.TV.Spacing.md)

                HStack(alignment: .top, spacing: SwiftlyTokens.TV.Spacing.md) {
                    ForEach(store.pickerLooks()) { item in
                        choice(item, chosen: look == item, selection: selection)
                    }
                }
                .focusSection()
                .padding(.top, SwiftlyTokens.TV.Spacing.lg)

                settings(selection, look: look, wearable: wearable)
                    .padding(.top, SwiftlyTokens.TV.Spacing.md)

                Button { wearable ? close() : support(from: .use) } label: { Text(wearable ? "Verwenden" : "Unterstützer werden") }
                    .buttonStyle(.tv())
                    .focused($focus, equals: .use)
                    .frame(maxWidth: .infinity)
                    .focusSection()
                    .padding(.top, SwiftlyTokens.TV.Spacing.lg)
            }
            .padding(.horizontal, Theme.edgePage)
            .padding(.vertical, Theme.edgeTop)
            .frame(maxWidth: .infinity)
        }
        .scrollIndicators(.hidden)
        .scrollClipDisabled()
        .defaultFocus($focus, .look(look.id))
        .background(alignment: .top) { LookGlowLayer(glow: .soft, anchoredToScreen: false).ignoresSafeArea() }
        .fullScreenCover(isPresented: $supports, onDismiss: { focus = SupportModel.shared.isSupporter ? .use : asked }) {
            MusicTVSupportPage(overLooks: true, home: home) { supports = false }.background(Theme.reason.ignoresSafeArea())
        }
        // From the support page the try-on goes on there; that page ends it.
        .onDisappear { if toSupport == nil, !supports { store.leaveLooks() } }
    }

    /// To the support page. A look being tried on waits for the purchase.
    private func support(from row: Target) {
        if let toSupport { return toSupport() }
        asked = row
        if store.isPreviewing { _ = store.keep() }
        supports = true
    }

    // MARK: Mock Start

    /// **Start is not under this page, so a stand-in is:** three cards of "Weiterhören" and its pill, in the colors of what is
    /// being tried.
    private var mock: some View {
        HStack(spacing: SwiftlyTokens.TV.Spacing.sm) {
            ForEach(0..<3, id: \.self) { index in
                HStack(spacing: SwiftlyTokens.TV.Spacing.sm) {
                    RoundedRectangle(cornerRadius: SwiftlyTVLook.button, style: .continuous)
                        .fill(LinearGradient(colors: [Theme.accent.opacity(0.55), Theme.accent.opacity(0.15)],
                                             startPoint: .topLeading, endPoint: .bottomTrailing))
                        .frame(width: 88, height: 88)
                    VStack(alignment: .leading, spacing: SwiftlyTokens.TV.Spacing.xs) {
                        Capsule().fill(Theme.font.opacity(0.7)).frame(width: index == 1 ? 96 : 120, height: 8)
                        Capsule().fill(Theme.fontQuiet.opacity(0.6)).frame(width: 76, height: 6)
                    }
                    .frame(maxWidth: .infinity, alignment: .leading)
                }
                .padding(SwiftlyTokens.TV.Spacing.xs)
                .frame(width: 270)
                .background(Theme.area, in: RoundedRectangle(cornerRadius: SwiftlyTVLook.poster, style: .continuous))
            }
            Text("Weiterhören")
                .font(Theme.small)
                .foregroundStyle(Theme.onAccent)
                .padding(.horizontal, SwiftlyTokens.TV.Spacing.md)
                .frame(height: 56)
                .background(Theme.accent, in: Capsule())
        }
        .padding(SwiftlyTokens.TV.Spacing.md)
        .background(Theme.groupsArea.opacity(0.7),
                    in: RoundedRectangle(cornerRadius: SwiftlyTVLook.card, style: .continuous))
        .accessibilityHidden(true)
    }

    // MARK: Looks

    private func choice(_ item: Look, chosen: Bool, selection: LookSelection) -> some View {
        let locked = !store.isOpen(item)
        return Button { store.pick(item) } label: {
            VStack(spacing: SwiftlyTokens.TV.Spacing.sm) {
                SwiftlyLookCard(look: item, size: 136)
                    .overlay {
                        RoundedRectangle(cornerRadius: 136 * 0.225 + 8, style: .continuous)  // lint-components: allow tv odd radius pending (Design)
                            .strokeBorder(Theme.font, lineWidth: 4)
                            .padding(-8)
                            .opacity(chosen ? 1 : 0)
                    }
                    .opacity(locked ? 0.45 : 1)
                    .overlay(alignment: .bottomTrailing) {
                        if locked {
                            Image(icon: "lock.fill")
                                .font(.app(size: 20, weight: .bold))  // lint-components: allow tv type role pending (Design)
                                .foregroundStyle(Theme.font)
                                .frame(width: 40, height: 40)
                                .background(Theme.raised, in: Circle())
                                .offset(x: 8, y: 8)
                                .accessibilityHidden(true)
                        }
                    }
                Text(item.name)
                    .font(Theme.small)
                    .foregroundStyle(chosen ? Theme.font : Theme.fontQuiet)
                    .lineLimit(1)
                    .minimumScaleFactor(0.7)
            }
            // Ten looks at 164 were wider than the page: each takes its share, 164 at most.
            .frame(maxWidth: 164)
        }
        .buttonStyle(TileStyle(lifts: true))
        .focused($focus, equals: .look(item.id))
        .accessibilityLabel(Text(item.name))
        .accessibilityValue(locked ? Text("Nur für Unterstützer") : Text(verbatim: ""))
        .accessibilityAddTraits(chosen ? [.isButton, .isSelected] : .isButton)
    }

    // MARK: Settings

    /// Always the same rows, so the page does not jump between looks.
    private func settings(_ selection: LookSelection, look: Look, wearable: Bool) -> some View {
        VStack(spacing: 0) {
            // The season's extra (Winter: Schneefall) can be switched, as on the other devices: text left, state right.
            if look.availability.flatMap({ $0.isActive(at: LookClock.now) ? $0 : nil }) != nil {
                effectsRow(look: look)
                Rectangle().fill(Theme.line).frame(height: 1)
            }
            glowRow(selection, look: look)
            Rectangle().fill(Theme.line).frame(height: 1)
            accentRow(selection, look: look, wearable: wearable)
        }
        .padding(SwiftlyTokens.TV.Spacing.xs)
        .background(Theme.area, in: RoundedRectangle(cornerRadius: SwiftlyTVLook.group, style: .continuous))
        .frame(maxWidth: 1300)
        // The focus section spans the page, so Down from any look finds it (the box is narrower than the row of looks).
        .frame(maxWidth: .infinity)
        .focusSection()
    }

    private func effectsRow(look: Look) -> some View {
        Button { store.effectsOn.toggle() } label: {
            HStack(spacing: SwiftlyTokens.TV.Spacing.md) {
                LookEffects.switchTitle(look)
                Spacer(minLength: 40)
                Text(store.effectsOn ? "Ein" : "Aus")
                    .foregroundStyle(focus == .effects ? Theme.reason.opacity(0.7) : Theme.fontQuiet)
            }
        }
        .buttonStyle(.tvRow())
        .focused($focus, equals: .effects)
        .accessibilityAddTraits(.isToggle)
        .accessibilityValue(Text(store.effectsOn ? "Ein" : "Aus"))
    }

    /// **The glow of the start page: Aus, Dynamisch, Farbe**, three pills in one row, the chosen one filled. Every pill
    /// stays reachable also while a look that may not be worn yet is tried (that is how one goes back); text and fill
    /// are set together so the focused or chosen pill never turns white on white.
    private func glowRow(_ selection: LookSelection, look: Look) -> some View {
        HStack(spacing: SwiftlyTokens.TV.Spacing.md) {
            Text("Startseiten-Schein")
                .font(.app(size: 30, weight: .medium))  // lint-components: allow tv type role pending (Design)
                .foregroundStyle(Theme.font)
            Spacer(minLength: 40)
            HStack(spacing: SwiftlyTokens.TV.Spacing.sm) {
                ForEach(LookGlow.choices, id: \.self) { glow in
                    let chosen = selection.palette.glow == glow
                    Button {
                        var next = selection
                        next.glow = glow == look.defaultGlow ? nil : glow
                        store.put(on: next)
                    } label: {
                        Text(glow.name)
                            .font(Theme.small)
                            .foregroundStyle(chosen ? Theme.reason : Theme.font)
                            .padding(.horizontal, SwiftlyTokens.TV.Spacing.md)
                            .frame(height: 56)
                            .background(chosen ? Theme.font : Theme.raised, in: Capsule())
                    }
                    .buttonStyle(TileStyle(lifts: true))
                    .focused($focus, equals: .glowChoice(glow.rawValue))
                    .accessibilityAddTraits(chosen ? [.isButton, .isSelected] : .isButton)
                }
            }
            .focusSection()
        }
        .padding(.horizontal, SwiftlyTokens.TV.Spacing.md)
        .frame(height: Theme.rowsHeight + 20)
    }

    /// **The accent color is a supporter's tool**: the five dots for a supporter, the way to the support page for everyone else.
    @ViewBuilder private func accentRow(_ selection: LookSelection, look: Look, wearable: Bool) -> some View {
        if SupportModel.shared.isSupporter {
            accents(selection, look: look)
                .disabled(!wearable)
                .opacity(wearable ? 1 : 0.5)
        } else {
            Button { support(from: .accentRow) } label: {
                HStack(spacing: SwiftlyTokens.TV.Spacing.md) {
                    Text("Akzentfarbe")
                    Spacer(minLength: 40)
                    Text("Unterstützer werden").foregroundStyle(focus == .accentRow ? Theme.reason.opacity(0.7) : Theme.fontQuiet)
                }
            }
            .buttonStyle(.tvRow())
            .focused($focus, equals: .accentRow)
        }
    }

    private func accents(_ selection: LookSelection, look: Look) -> some View {
        HStack(spacing: SwiftlyTokens.TV.Spacing.md) {
            Text("Akzentfarbe")
                .font(.app(size: 30, weight: .medium))  // lint-components: allow tv type role pending (Design)
                .foregroundStyle(Theme.font)
            Spacer(minLength: 40)
            HStack(spacing: SwiftlyTokens.TV.Spacing.sm) {
                ForEach(LookAccent.all) { accent in
                    let chosen = selection.palette.accent == accent
                    Button {
                        var next = selection
                        next.accentID = accent == look.accent ? nil : accent.id
                        store.put(on: next)
                    } label: {
                        Circle()
                            .fill(accent.mainColor)
                            .frame(width: 44, height: 44)
                            .padding(SwiftlyTokens.TV.Spacing.xs)
                            .overlay { Circle().strokeBorder(Theme.font, lineWidth: 3).opacity(chosen ? 1 : 0) }
                    }
                    .buttonStyle(TileStyle(lifts: true))
                    .focused($focus, equals: .accent(accent.id))
                    .accessibilityLabel(Text(Self.accentName(accent)))
                    .accessibilityAddTraits(chosen ? [.isButton, .isSelected] : .isButton)
                }
            }
            .focusSection()
        }
        .padding(.horizontal, SwiftlyTokens.TV.Spacing.md)
        .frame(height: Theme.rowsHeight + 20)
    }
}
