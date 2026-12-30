#if targetEnvironment(macCatalyst)
import SwiftUI
import SwiftlyDesign
import UIKit

// The Mac window of the iPad app, shared by Swiftly Player and Swiftly Music.

/// The Mac window of the iPad app shows no title next to its traffic lights: the page says where you are, as on the iPad. Set on every scene as it becomes active.
enum CatalystTitleBar {
    @MainActor private static var sizedOnce = false
    /// The smallest window, as the 77 % build had it (1024 × 700 points of iPad layout were 790 × 540 on the Mac screen): the window
    /// is measured on screen now, `MacScale` draws the page at 88 % inside it, so the layout is still wider than the iPad's compact.
    private static let smallest = CGSize(width: 790, height: 540)
    @MainActor static func hide() {
        SwiftlyMacPush.install()
        // A window that comes up behind other apps is seen before it is ever active: its bar goes with the first sight of it.
        for name in [UIScene.willConnectNotification, UIScene.willEnterForegroundNotification] {
            NotificationCenter.default.addObserver(forName: name, object: nil, queue: .main) { note in
                let scene = note.object as? UIWindowScene
                MainActor.assumeIsolated { if let scene { bare(scene) } }
            }
        }
        NotificationCenter.default.addObserver(forName: UIScene.didActivateNotification, object: nil, queue: .main) { _ in
            MainActor.assumeIsolated {
                for scene in UIApplication.shared.connectedScenes.compactMap({ $0 as? UIWindowScene }) {
                    bare(scene)
                    // The strip macOS slides in when the pointer reaches the top (full screen) takes the window's look:
                    // dark like the app, never the light system bar.
                    for window in scene.windows { window.overrideUserInterfaceStyle = .dark; TitleBarDoubleClick.install(on: window) }
                    // Never narrower than the iPad layout: a narrow window turned compact and drew the iPhone tab bar.
                    scene.sizeRestrictions?.minimumSize = Self.smallest
                    // Start size: wide enough for three or four tiles in a row (Optimize for Mac draws at 100 %; `MacScale` shrinks the drawing to 88 %). Once per launch,
                    // and only when the window came up smaller; a window the user made larger stays.
                    // (`requestGeometryUpdate(.Mac…)` does not move a Catalyst window; raising the minimum does.)
                    if !Self.sizedOnce, scene.coordinateSpace.bounds.width < 1280 {
                        Self.sizedOnce = true
                        scene.sizeRestrictions?.minimumSize = CGSize(width: 1280, height: 800)
                        Task { @MainActor in
                            try? await Task.sleep(for: .milliseconds(400))
                            scene.sizeRestrictions?.minimumSize = Self.smallest
                        }
                    }
                }
            }
        }
    }

    /// No title, no toolbar, no line under them.
    @MainActor private static func bare(_ scene: UIWindowScene) {
        // Also for a window that comes up wide and is never raised: without it such a window kept the system's own, much larger minimum.
        if scene.sizeRestrictions?.minimumSize.width != 1280 { scene.sizeRestrictions?.minimumSize = Self.smallest }
        scene.title = ""
        scene.titlebar?.titleVisibility = .hidden
        scene.titlebar?.toolbar = nil
        scene.titlebar?.separatorStyle = .none
    }
}

/// **Double-click in the titlebar strip does what the system setting says** (#102). The app draws under the titlebar, so the
/// click reached the page and the window never zoomed. A double tap on the window in the top strip asks the AppKit window
/// for what System Settings > Desktop & Dock > "Double-click a window's title bar to" holds: Fill (zoom), Minimise, or nothing.
@MainActor final class TitleBarDoubleClick: NSObject, UIGestureRecognizerDelegate {
    private static let shared = TitleBarDoubleClick()
    private static let installed = NSHashTable<UIWindow>.weakObjects()
    /// The strip the traffic lights sit in.
    private static let strip: CGFloat = 28

    static func install(on window: UIWindow) {
        #if DEBUG
        if ProcessInfo.processInfo.arguments.contains("-SwiftlyNoTitleDouble") { return }
        #endif
        guard !installed.contains(window) else { return }
        installed.add(window)
        let tap = UITapGestureRecognizer(target: shared, action: #selector(doubleClicked))
        tap.numberOfTapsRequired = 2
        tap.cancelsTouchesInView = false
        tap.delegate = shared
        window.addGestureRecognizer(tap)
    }

    func gestureRecognizer(_ gestureRecognizer: UIGestureRecognizer, shouldReceive touch: UITouch) -> Bool {
        guard let window = touch.window, touch.location(in: window).y < Self.strip else { return false }
        Self.before = Self.window.flatMap { Self.rect($0, "frame") }
        return true
    }

    func gestureRecognizer(_ gestureRecognizer: UIGestureRecognizer,
                           shouldRecognizeSimultaneouslyWith other: UIGestureRecognizer) -> Bool { true }

    /// The window's frame when the second click went down.
    private static var before: CGRect?

    @objc private func doubleClicked() {
        // Where the system takes the double-click itself (measured per system, not known in advance), ours would undo it at once: the
        // window grew and shrank again. So it gets a moment, and ours only acts on a window that stands as it did.
        let before = Self.before
        #if DEBUG
        // How it was, for comparison.
        if ProcessInfo.processInfo.arguments.contains("-SwiftlyTitleDoubleAtOnce") { act(); return }
        #endif
        Task { @MainActor in
            try? await Task.sleep(for: .milliseconds(120))
            guard let window = Self.window, before == nil || Self.rect(window, "frame") == before else { return }
            act()
        }
    }

    private static func rect(_ object: NSObject, _ key: String) -> CGRect? { (object.value(forKey: key) as? NSValue)?.cgRectValue }

    private static var window: NSObject? {
        guard let type = NSClassFromString("NSApplication") as? NSObject.Type, let app = type.value(forKey: "sharedApplication") as? NSObject else { return nil }
        return (app.value(forKey: "keyWindow") as? NSObject) ?? (app.value(forKey: "windows") as? [NSObject])?.first
    }

    private func act() {
        guard let window = Self.window else { return }
        switch UserDefaults.standard.string(forKey: "AppleActionOnDoubleClick") {
        case "None": return
        case "Minimize": window.perform(NSSelectorFromString("performMiniaturize:"), with: nil)
        default: Self.toggleFill(window)
        }
    }

    /// The frame the window had before "Fill" took the screen; the next double-click gives it back.
    private static var beforeFill: CGRect?

    /// **Fill and back, decided by the window's size**, not by AppKit's own zoom state. `performZoom:` asked the Catalyst window
    /// "are you zoomed?" and got yes at any size (measured: 1300 × 800 and the full screen both said yes), so a double-click
    /// went big, then did nothing, then big again (15.12.).
    private static func toggleFill(_ window: NSObject) {
        guard let frame = rect(window, "frame"), let screen = window.value(forKey: "screen") as? NSObject,
              let visible = rect(screen, "visibleFrame"),
              let method = class_getInstanceMethod(type(of: window), NSSelectorFromString("setFrame:display:animate:"))
        else { window.perform(NSSelectorFromString("performZoom:"), with: nil); return }
        typealias SetFrame = @convention(c) (AnyObject, Selector, CGRect, Bool, Bool) -> Void
        let set = unsafeBitCast(method_getImplementation(method), to: SetFrame.self)
        let filled = abs(frame.width - visible.width) < 12 && abs(frame.height - visible.height) < 12
        let target: CGRect
        if filled {
            target = beforeFill ?? CGRect(x: visible.midX - 640, y: visible.midY - 400, width: 1280, height: 800)
            beforeFill = nil
        } else {
            beforeFill = frame
            target = visible
        }
        set(window, NSSelectorFromString("setFrame:display:animate:"), target, true, true)
    }
}

/// **The Mac's own size step between "Scale to iPad" (77 %) and "Optimize for Mac" (100 %).** 77 % is a bit too
/// small, 100 % too big. The app is laid out in a window `1 / factor` larger and drawn
/// `factor` smaller, so everything (type, tiles, bars) follows by one number. The window's own safe area (the title bar)
/// is handed on in the scaled measure.
struct MacScale: ViewModifier {
    static let factor: CGFloat = 0.88
    @State private var inset = EdgeInsets()
    /// Where the window's content starts on screen: negative in full screen, where the hidden title bar's strip lies above the
    /// visible edge and the page would be cut off there.
    @State private var up: CGFloat = 0
    func body(content: Content) -> some View {
        let f = Self.factor
        ZStack {
            // Measured where the safe area still applies; the scaled copy below ignores it.
            Color.clear.onGeometryChange(for: EdgeInsets.self) { $0.safeAreaInsets } action: { inset = $0 }
            Color.clear.onGeometryChange(for: CGFloat.self) { $0.frame(in: .global).minY } action: { up = $0 }
            MacTopRoom.Probe().allowsHitTesting(false)
            GeometryReader { geo in
                content
                    .environment(\.swiftlyGlobalScale, f)
                    .safeAreaPadding(EdgeInsets(top: inset.top / f, leading: inset.leading / f,
                                                bottom: inset.bottom / f, trailing: inset.trailing / f))
                    // Full screen: the system hides the title bar's strip and reports no room for it; the same 32 pt stay free on top
                    // so the search row and the sidebar stand where they do in the window. A real margin, since the
                    // pages place their top rows by their own safe-area rules.
                    .frame(width: geo.size.width / f, height: geo.size.height / f)
                    .scaleEffect(f, anchor: .topLeading)
                    .frame(width: geo.size.width, height: geo.size.height, alignment: .topLeading)
                    // **Dragging the window's edge is not an animation.** UIKit runs each size step of a Mac window inside an
                    // animation block, so every size-bound part of the page animated toward each new size. The new size is taken at once.
                    .transaction(value: geo.size) { $0.disablesAnimations = true }
            }
            .ignoresSafeArea()
        }
    }
}

/// **Full screen keeps the title bar's room**. In the window UIKit reports 32 pt of safe area on
/// top (the hidden title bar) and every page's header takes it; in full screen the window starts below the notch and UIKit
/// reports none, so the header stood at the very edge. The root controller gets the same 32 pt as additional safe area:
/// the pages' backgrounds still run to the top, only what respects the safe area (search row, sidebar rows, headers) moves.
enum MacTopRoom {
    /// The additional room is whatever the system's own top inset lacks to 32 pt, recomputed whenever the safe area changes,
    /// so system plus additional stays 32 pt through the full-screen transition and the header never jumps.
    @MainActor static func apply(_ window: UIWindow?) {
        guard let window, let root = window.rootViewController else { return }
        let want = max(0, 32 - window.safeAreaInsets.top)
        if root.additionalSafeAreaInsets.top != want { root.additionalSafeAreaInsets.top = want }
    }

    /// A view with no picture that hears every safe-area change of its window and keeps the room right.
    struct Probe: UIViewRepresentable {
        final class Hear: UIView {
            override func safeAreaInsetsDidChange() { super.safeAreaInsetsDidChange(); MacTopRoom.apply(window) }
            override func didMoveToWindow() { super.didMoveToWindow(); MacTopRoom.apply(window) }
            override func layoutSubviews() { super.layoutSubviews(); MacTopRoom.apply(window) }
        }
        func makeUIView(context: Context) -> Hear { let v = Hear(); v.isUserInteractionEnabled = false; return v }
        func updateUIView(_ view: Hear, context: Context) {}
    }
}
#endif
