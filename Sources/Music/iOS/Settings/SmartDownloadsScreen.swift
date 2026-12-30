import SwiftlyDesign
import SwiftUI
import SwiftlyMusicCore

/// **Smart Downloads**, the subpage behind Downloads: how much music the device keeps by itself, which kinds, and how it
/// is going. The core words every text and decides the state; this file formats the bytes and lays it out. The kinds dim
/// while the budget is off.
struct SmartDownloadsScreen: View {
    @State private var budgetOpen = false

    private let session = AppCore.shared.session

    private var model: SmartDownloadsModel { session.smartDownloads }
    private var view: SmartDownloadsView { model.view }
    private var settings: MusicSettingsModel { session.settings }
    private var on: Bool { view.settings.budget != .off }

    var body: some View {
        MusicSubpage(title: view.title) {
            SettingGroup(title: "Speicher") {
                SwiftlyRow(.navigation, symbol: "internaldrive", title: Text("Höchstens"),
                           value: view.budgetChoices.first(where: \.selected)?.label, action: { budgetOpen = true })
            }
            SettingGroup(title: "Automatisch laden") {
                ForEach(view.kindChoices, id: \.kind) { choice in
                    SwiftlyRow(.toggle, symbol: MusicSettingsWords.symbol(choice.kind), title: Text(verbatim: choice.label),
                               isOn: Binding(get: { on && choice.on }, set: { settings.setSmartKind(choice.kind, on: $0) }))
                        .disabled(!on)
                }
            }
            if on { SmartDownloadsStatus(model: model) }
        }
        .onAppear { model.foreground() }
        .overlay(alignment: .topTrailing) {
            MusicFullMenu(opened: $budgetOpen, title: "Höchstens",
                          entries: view.budgetChoices.enumerated().map { Entry(id: $0.offset, choice: $0.element) },
                          label: { $0.choice.label },
                          isSelected: { $0.choice.selected },
                          select: { settings.setSmartBudget($0.choice.budget) })
        }
    }

    private struct Entry: Identifiable {
        let id: Int
        let choice: SmartBudgetChoice
    }
}

/// Under the groups: what it is doing, how much lies here, the bar; a retry where it failed.
struct SmartDownloadsStatus: View {
    let model: SmartDownloadsModel
    @Environment(\.wide) private var wide
    private var view: SmartDownloadsView { model.view }

    var body: some View {
        VStack(alignment: .leading, spacing: SwiftlyTokens.Spacing.sm) {
            HStack(alignment: .firstTextBaseline) {
                Text(verbatim: view.status)
                Spacer(minLength: SwiftlyTokens.Spacing.sm)
                if case .error = view.state {
                    Button { model.refresh() } label: {
                        Text("Erneut versuchen").foregroundStyle(Theme.accent)
                            .padding(.vertical, SwiftlyTokens.Spacing.lg)
                            .contentShape(Rectangle())
                    }
                    .buttonStyle(Theme.PressButton())
                    // The quiet line gets a 44 pt target without moving the bar under it.
                    .padding(.vertical, -SwiftlyTokens.Spacing.lg)
                } else {
                    Text(verbatim: MusicSettingsWords.size(view.autoBytes)).monospacedDigit()
                }
            }
            .growing(13)   // token-lint: allow quiet line under a group
            .foregroundStyle(Theme.fontQuiet)
            SwiftlyProgress(view.fraction, mode: .row)
                .animation(Theme.progressTravel, value: view.fraction)
                .accessibilityHidden(true)
        }
        .padding(.horizontal, Theme.margin(wide: wide) + SwiftlyTokens.Spacing.rowPadH)
        .padding(.top, SwiftlyTokens.Spacing.lg)
        .accessibilityElement(children: .contain)
    }
}
