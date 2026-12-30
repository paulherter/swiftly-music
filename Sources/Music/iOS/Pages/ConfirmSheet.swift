import SwiftUI
import SwiftlyDesign

/// One answer of a `ConfirmSheet`.
struct ConfirmAnswer: Identifiable {
    let id = UUID()
    let symbol: String
    let text: String
    var cautionary = false
    let perform: () -> Void
}

/// **A question as the sheet from below**: a title, an optional quiet note, one row per answer, Abbrechen. The sheet itself
/// is the app's one (`ActionSheetHost`), so it stands above the tab bar; this view only drives it from a page's flag.
struct ConfirmSheet: View {
    @Binding var opened: Bool
    let title: String
    var note: String?
    let answers: [ConfirmAnswer]

    var body: some View {
        Color.clear
            .allowsHitTesting(false)
            .accessibilityHidden(true)
            .onChange(of: opened) { _, now in
                guard now else { return }
                ActionSheetState.shared.open(ActionSheetRequest(
                    title: title, note: note,
                    actions: answers.map { SwiftlySheetAction(symbol: $0.symbol, title: Text(verbatim: $0.text), cautionary: $0.cautionary, perform: $0.perform) },
                    onClose: { opened = false }))
            }
    }
}
