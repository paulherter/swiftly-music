import SwiftUI
import SwiftlyDesign

// The profile on iPad and Mac: a list on the left, the page of the chosen row on the right. No `AppModel` and no core in this
// file, so Swiftly Player and Swiftly Music draw the same columns.

#if os(iOS)
/// **The two columns of the profile**, with the hairline between them and the one X that closes the place.
struct ProfileSplit<List: View, Column: View>: View {
    /// The route of the row whose page stands on the right.
    let shown: AnyHashable
    /// Counts up to build the right column anew although the same row stays chosen.
    let visit: Int
    /// How one page gives way to the next; `nil`: at once.
    var swap: Animation?
    /// A row of the list was tapped.
    let drive: (any Hashable) -> Void
    @ViewBuilder let list: () -> List
    @ViewBuilder let column: () -> Column
    @Environment(\.placeClose) private var placeClose

    private struct Page: Hashable {
        let shown: AnyHashable
        let visit: Int
    }

    var body: some View {
        // The list column takes 45 % of the width upright (never less than 340), so the page beside it keeps room
        // for its values (Funde-2: „Automati…“, „10 / 1…“ at 744 pt wide).
        GeometryReader { geo in columns(listWidth: min(Theme.profileListWidth, max(340, geo.size.width * 0.45))) }
            // Risen from below over the whole screen: one X at the top right closes it, on the line of the column titles.
            .overlay(alignment: .topTrailing) {
                if let placeClose {
                    placeClose.button
                        .padding(.trailing, Theme.margin(wide: true))
                        .padding(.top, Theme.placeHeaderTop(columns: true))
                }
            }
    }

    private func columns(listWidth: CGFloat) -> some View {
        let page = Page(shown: shown, visit: visit)
        return HStack(spacing: 0) {
            list()
                .environment(\.profileDrive, drive)
                .environment(\.profileShown, shown)
                .environment(\.padColumnRoot, true)
                .environment(\.placeClose, nil)
                .frame(width: listWidth)
            Rectangle().fill(SwiftlyTokens.Colors.borderHairline.color).frame(width: SwiftlyPartsTheme.tabHairline).ignoresSafeArea()
            // Both pages lie over each other while one fades into the next.
            ZStack {
                column()
                    .environment(\.placeClose, nil)
                    .environment(\.closeOverColumn, placeClose != nil)
                    .id(page)
                    .transition(.opacity)
            }
            .animation(swap, value: page)
            .frame(maxWidth: .infinity)
        }
    }
}

/// The column's navigation stack. `start` counts when the column is built; after that the stack goes its own way.
struct ProfileColumnStack<Root: View>: View {
    @State private var path: NavigationPath
    private let root: Root

    init(start: NavigationPath, @ViewBuilder root: () -> Root) {
        _path = State(initialValue: start)
        self.root = root()
    }

    var body: some View {
        // The lift after a long press is not a tap (`SwiftlyPressGate`), as in the tab stacks.
        NavigationStack(path: Binding(get: { path }, set: { new in
            #if os(iOS)
            if new.count > path.count && SwiftlyPressGate.swallowsTap { return }
            #endif
            path = new
        })) { root }
    }
}
#endif

private struct ProfileDriveKey: EnvironmentKey { nonisolated(unsafe) static var defaultValue: ((any Hashable) -> Void)? = nil }
extension EnvironmentValues {
    /// Set on the iPad's profile list: a row shows its page in the column beside it instead of pushing it over the list.
    var profileDrive: ((any Hashable) -> Void)? {
        get { self[ProfileDriveKey.self] }
        set { self[ProfileDriveKey.self] = newValue }
    }
}

/// A row of the profile that opens a page: a push on the phone, the right column on the iPad, the page the Mac's
/// navigator pushes (the Mac sets `profileDrive`).
struct ProfileLink<Value: Hashable, Label: View>: View {
    let value: Value
    @ViewBuilder var label: () -> Label
    @Environment(\.profileDrive) private var drive
    @Environment(\.profileShown) private var shown

    var body: some View {
        if let drive {
            Button(action: { if !SwiftlyScrollGate.swallowsTap { drive(value) } }, label: label)
                .swiftlyListensForScroll()
                // The row whose page stands in the right column is marked, like the sidebar's chosen area. The whole row, cut by the
                // group's corners (`CardView` clips): rounded at the group's ends, square inside it, and the pointer's
                // highlight the same row, not a capsule of its own.
                .background(shown == AnyHashable(value) ? SwiftlyTokens.Colors.surfaceSelected.color : .clear)
                #if os(iOS)
                .contentShape(.hoverEffect, Rectangle())
                #endif
        } else {
            PlacePushLink(value: value, label: label)
        }
    }
}

/// **A row that pushes a page inside the profile's sheet.** On iOS 18 a `NavigationLink` there also opened while the finger only scrolled
/// (F-455: 7 of 8 scrolls), and asking in the stack's path did not stop it; the rows that are a `Button` and ask
/// `SwiftlyScrollGate` themselves stayed shut (5 of 5). So on iOS 18 this row is such a button. From iOS 26 on, on the Mac and
/// outside the sheet (`placePush` is `nil`) it is the plain `NavigationLink`.
struct PlacePushLink<Value: Hashable, Label: View>: View {
    let value: Value
    @ViewBuilder var label: () -> Label
    @Environment(\.placePush) private var push

    var body: some View {
        if let push {
            Button(action: { if !SwiftlyScrollGate.swallowsTap { push(value) } }, label: label).swiftlyListensForScroll()
        } else {
            NavigationLink(value: value, label: label)
        }
    }
}

/// **A button inside the profile's sheet.** On iOS 18 a finger that only scrolls the sheet also pressed the button under it (F-459, seen on
/// "Wiedergabe stoppen"); this one stays still until the scroll is over. From iOS 26 on, on the Mac and the TV it is a plain `Button`.
struct PlaceButton<Label: View>: View {
    let action: () -> Void
    @ViewBuilder var label: () -> Label

    var body: some View {
        Button(action: { if !SwiftlyScrollGate.swallowsTap { action() } }, label: label).swiftlyListensForScroll()
    }
}

private struct PlacePushKey: EnvironmentKey { nonisolated(unsafe) static var defaultValue: ((any Hashable) -> Void)? = nil }
extension EnvironmentValues {
    /// Pushes a page onto the sheet's own stack; set by `PlaceStack` before iOS 26 only.
    var placePush: ((any Hashable) -> Void)? {
        get { self[PlacePushKey.self] }
        set { self[PlacePushKey.self] = newValue }
    }
}

extension EnvironmentValues {
    /// The route whose page the iPad profile's right column shows.
    @Entry var profileShown: AnyHashable? = nil
}
