import JellyfinKit
import SwiftlyDesign
import SwiftUI

/// **The looks on the page "Aussehen"** of iPhone, iPad and Mac: the Player's looks panel (`LooksPanel`) with Music's icons.
/// Same parts, same order. Who does not support may try every look while the page is open; the row below leads to the support page.
struct MusicLooks: View {
    /// The page's side margin: the strip runs to its edges, the first look starts on the margin.
    let margin: CGFloat
    /// All looks side by side in lines (the Mac's window) instead of a strip.
    var grid = false
    private var store: LookStore { .shared }

    var body: some View {
        let selection = store.selection
        let look = selection.look
        VStack(alignment: .leading, spacing: 0) {
            if grid {
                LazyVGrid(columns: [GridItem(.adaptive(minimum: SwiftlyLookMetric.choiceColumn), spacing: SwiftlyLookMetric.stripGap, alignment: .top)],
                          alignment: .leading, spacing: SwiftlyTokens.Spacing.lg) { cards(look) }
                    .padding(.top, SwiftlyLookMetric.stripTop)
                    .accessibilityElement(children: .contain)
            } else { ScrollViewReader { reader in
                ScrollView(.horizontal) {
                    HStack(alignment: .top, spacing: SwiftlyLookMetric.stripGap) {
                        cards(look)
                    }
                    // Room for the ring and the lock, which reach past the tile.
                    .padding(.top, SwiftlyLookMetric.stripTop)
                    .padding(.bottom, SwiftlyLookMetric.stripBottom)
                }
                .scrollIndicators(.hidden)
                .contentMargins(.horizontal, margin, for: .scrollContent)
                .padding(.horizontal, -margin)
                .onAppear { reader.scrollTo(look.id, anchor: .center) }
            }
            .accessibilityElement(children: .contain) }

            if grid {
                windowSettings(selection, look: look).padding(.horizontal, -margin)   // the group brings the margin
            } else {
                settings(selection, look: look)
                    .padding(.top, SwiftlyLookMetric.panelGroupTop)
            }

            if MusicSupport.offered, !SupportModel.shared.isSupporter {
                SettingGroup { MusicSupportEntry() }.padding(.horizontal, -margin)   // the group brings the margin
            }
        }
        .padding(.horizontal, margin)   // the groups of a settings page bring their own margin, this block does too
        .tint(Theme.accent)
        .onDisappear { store.leaveLooks() }
        .onAppear { MusicSupport.shared.looksShown() }
        .onChange(of: MusicSupport.shared.looksAsked) { _, asked in if asked { MusicSupport.shared.looksShown() } }
    }

    private func cards(_ look: Look) -> some View {
        ForEach(store.pickerLooks()) { item in
            SwiftlyLookCard(choice: item.name, tile: SwiftlyLookCard(look: item, size: SwiftlyLookMetric.choiceIcon),
                            chosen: look == item, locked: !store.isOpen(item), lockedNote: Text("Nur für Unterstützer"),
                            lockGlyph: Image(icon: "lock.fill", size: 10), colors: .app) {
                #if !targetEnvironment(macCatalyst)
                if look != item { SwiftlyHaptics.select() }
                #endif
                store.pick(item)
            }
            .accessibilityIdentifier("look-\(item.id)")
            .id(item.id)
        }
    }

    private func settings(_ selection: LookSelection, look: Look) -> some View {
        VStack(spacing: 0) {
            if look.availability?.isActive(at: LookClock.now) == true {
                SwiftlyLookRow(LookEffects.switchTitle(look), colors: .app) {
                    // The settings' own switch: the Mac's is smaller and loses its colour in a window behind another.
                    SwiftlySwitch(isOn: Binding(get: { store.effectsOn }, set: { store.effectsOn = $0 }), onFill: Theme.accent,
                                  label: LookEffects.switchTitle(look))
                }
                SwiftlyLookDivider(colors: .app)
            }
            SwiftlyLookRow(Text("Startseiten-Schein"), colors: .app) {
                AppParts.segments(options: LookGlow.choices, value: selection.palette.glow, title: \.name) { glow in
                    change(selection) { $0.glow = glow == look.defaultGlow ? nil : glow }
                }
            }
            // The Mac has no icon that can be switched.
            if !ProcessInfo.processInfo.isMacCatalystApp {
                SwiftlyLookDivider(colors: .app)
                SwiftlyLookRow(toggle: Text("App-Icon zum Look"), enabled: look.iconName != nil,
                               isOn: Binding(get: { look.iconName != nil && selection.usesLookIcon != false },
                                             set: { on in change(selection) { $0.usesLookIcon = on ? nil : false } }), colors: .app)
            }
            if offersAccent {
                SwiftlyLookDivider(colors: .app)
                SwiftlyLookRow(Text("Akzentfarbe"), colors: .app) {
                    accent(selection, look: look)
                }
            }
        }
        .swiftlyLookGroup(.app, wearable: true)
    }

    /// Without a way to the support page there is no row for it.
    private var offersAccent: Bool { MusicSupport.offered || SupportModel.shared.isSupporter }

    /// The accent colour is a supporter's tool, as in the Player: the dots, or the way to the support page.
    @ViewBuilder private func accent(_ selection: LookSelection, look: Look) -> some View {
        if SupportModel.shared.isSupporter {
            AccentDots(chosen: selection.palette.accent) { accent in
                change(selection) { $0.accentID = accent == look.accent ? nil : accent.id }
            }
        } else {
            SwiftlyLookCard(pill: Text("Unterstützer werden"), mark: EmptyView?.none, fill: Theme.area, colors: .app) { MusicSupport.shared.open() }
        }
    }

    /// The same points in the rows of the Mac's window, which has no icon to switch.
    private func windowSettings(_ selection: LookSelection, look: Look) -> some View {
        SettingGroup {
            if look.availability?.isActive(at: LookClock.now) == true {
                SwiftlyRow(.toggle, title: LookEffects.switchTitle(look), isOn: Binding(get: { store.effectsOn }, set: { store.effectsOn = $0 }))
            }
            SwiftlyRow(.action, title: Text("Startseiten-Schein"))
                .inWindow(.menu(LookGlow.choices.map { glow in
                    SwiftlyRowChoice(id: "\(glow)", text: glow.name, selected: selection.palette.glow == glow) {
                        change(selection) { $0.glow = glow == look.defaultGlow ? nil : glow }
                    }
                }))
            if offersAccent {
                HStack(spacing: 0) {
                    Text("Akzentfarbe").growing(SwiftlyWindowMetric.rowTitle.size, .medium).foregroundStyle(Theme.font)
                    Spacer(minLength: SwiftlyTokens.Spacing.md)
                    accent(selection, look: look)
                        .padding(.trailing, SupportModel.shared.isSupporter ? -SwiftlyTokens.Spacing.sm : 0)   // the last dot stands on the edge, its hit area reaches past it
                }
                .padding(.horizontal, SwiftlyWindowMetric.rowInset)
                .frame(height: SwiftlyWindowMetric.row)
                .overlay(alignment: .top) { SwiftlyWindowMetric.line.color.frame(height: SwiftlyPartsTheme.rowHairline).padding(.leading, SwiftlyWindowMetric.rowInset) }
            }
        }
    }

    private func change(_ selection: LookSelection, _ edit: (inout LookSelection) -> Void) {
        var next = selection
        edit(&next)
        store.put(on: next)
    }
}
