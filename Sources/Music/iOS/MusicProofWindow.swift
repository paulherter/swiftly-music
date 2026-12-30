#if DEBUG
import UIKit

/// DEBUG only, for scripted runs of the wide windows: `-MusicProofLandscape 1` lays the iPad's window on its side, and
/// `-MusicProofShot <png>` with `-MusicProofShotDelay <s>` has the app draw its own window into a file: the Mac's screen is
/// never captured.
@MainActor
enum MusicProofWindow {
    private static var scene: UIWindowScene? { UIApplication.shared.connectedScenes.compactMap { $0 as? UIWindowScene }.first }

    static func run() async {
        let defaults = UserDefaults.standard
        if defaults.string(forKey: "MusicProofLandscape") != nil {
            // iPadOS turns no app that stands in a window of its own, so the window itself lies down; the picture is turned back later.
            try? await Task.sleep(for: .seconds(1))
            if let window = scene?.keyWindow ?? scene?.windows.first {
                let size = window.bounds.size
                window.bounds = CGRect(x: 0, y: 0, width: max(size.width, size.height), height: min(size.width, size.height))
                window.transform = CGAffineTransform(rotationAngle: .pi / 2)
            }
        }
        #if targetEnvironment(macCatalyst)
        // A Mac window as narrow as someone may pull it: `-MusicProofWidth <points of the screen>`.
        let width = defaults.double(forKey: "MusicProofWidth")
        if width > 0, let scene {
            try? await Task.sleep(for: .seconds(1))
            var frame = scene.effectiveGeometry.systemFrame
            frame.size.width = width
            scene.requestGeometryUpdate(.Mac(systemFrame: frame)) { print("[music-ui] proof width: \($0)") }
        }
        if let window = appWindow() { print("[music-ui] least \(scene?.sizeRestrictions?.minimumSize ?? .zero) window \(window.value(forKey: "minSize") ?? "") content \(window.value(forKey: "contentMinSize") ?? "") frame \(window.value(forKey: "frame") ?? "")") }
        if let steps = defaults.string(forKey: "MusicProofClicks") { Task { await clicks(steps) } }
        #endif
        guard let path = defaults.string(forKey: "MusicProofShot") else { return }
        try? await Task.sleep(for: .seconds(max(defaults.double(forKey: "MusicProofShotDelay"), 1)))
        guard let window = scene?.keyWindow ?? scene?.windows.first else { return print("[music-ui] proof shot: no window") }
        let png = UIGraphicsImageRenderer(bounds: window.bounds).pngData { _ in
            window.drawHierarchy(in: window.bounds, afterScreenUpdates: false)
        }
        do {
            try png.write(to: URL(filePath: path))
            print("[music-ui] proof shot \(path)")
        } catch { print("[music-ui] proof shot: \(error)") }
    }

    #if targetEnvironment(macCatalyst)
    /// `-MusicProofClicks "9:120,300;12:400,500r;14:600,200h;15:shot name"`: at that second a click, a right click or only the pointer at a
    /// point of the window (from its top left corner), or a picture `<name>.png` into `-MusicProofDir`. The events go to the app's own
    /// window and nowhere else: the pointer of the Mac stays where it is. `key esc` and `key ,` (with command) press a key there,
    /// `text ABC` types.
    private static func clicks(_ steps: String) async {
        let began = Date()
        // The right click's menu is a window of the system no picture shows: its rows go into the log, then it closes.
        NotificationCenter.default.addObserver(forName: Notification.Name("NSMenuDidBeginTrackingNotification"), object: nil, queue: nil) { note in
            guard let menu = note.object as? NSObject, let items = menu.value(forKey: "itemArray") as? [NSObject] else { return }
            print("[music-ui] menu: \(items.compactMap { $0.value(forKey: "title") as? String }.joined(separator: " | "))"); fflush(stdout)
            let timer = Timer(timeInterval: 1, repeats: false) { _ in _ = menu.perform(NSSelectorFromString("cancelTracking")) }
            RunLoop.main.add(timer, forMode: .common)
        }
        for step in steps.split(separator: ";") {
            let parts = step.split(separator: ":", maxSplits: 1)
            guard parts.count == 2, let at = Double(parts[0]) else { continue }
            try? await Task.sleep(for: .seconds(max(at - Date().timeIntervalSince(began), 0)))
            if parts[1].hasPrefix("shot ") {
                guard let dir = UserDefaults.standard.string(forKey: "MusicProofDir"), let window = scene?.keyWindow ?? scene?.windows.first else { continue }
                let png = UIGraphicsImageRenderer(bounds: window.bounds).pngData { _ in window.drawHierarchy(in: window.bounds, afterScreenUpdates: false) }
                try? png.write(to: URL(filePath: dir + "/" + parts[1].dropFirst(5) + ".png"))
                continue
            }
            // `text ABC`: into the first field of the window, as if typed there.
            if parts[1].hasPrefix("text ") {
                var views: [UIView] = scene?.windows ?? []
                while !views.isEmpty {
                    let view = views.removeFirst()
                    if let field = view as? UITextField, field.accessibilityIdentifier == "share-code-input" || field.isFirstResponder {
                        field.insertText(String(parts[1].dropFirst(5))); break
                    }
                    views += view.subviews
                }
                continue
            }
            if parts[1] == "reach" { reach(); continue }
            if parts[1].hasPrefix("key ") { key(String(parts[1].dropFirst(4))); continue }
            let numbers = parts[1].trimmingCharacters(in: .letters).split(separator: ",").compactMap { Double($0) }
            guard numbers.count >= 2 else { continue }
            let point = CGPoint(x: numbers[0], y: numbers[1])
            // `c`: a click where no pointer was announced, as after a scroll under a resting pointer; `cr` the right one.
            let cold = parts[1].hasSuffix("c") || parts[1].hasSuffix("cr")
            for _ in 0 ..< (cold ? 0 : 3) {
                NotificationCenter.default.post(name: MusicProofPointer.moved, object: point)
                try? await Task.sleep(for: .milliseconds(60))
            }
            if parts[1].hasSuffix("h") { continue }
            // `z`: the window as large as the two numbers. `y`: the page under the point stands scrolled by the third number.
            if parts[1].hasSuffix("z"), numbers.count == 2, let limits = scene?.sizeRestrictions {
                let size = CGSize(width: numbers[0], height: numbers[1]), least = limits.minimumSize
                limits.minimumSize = .zero; limits.maximumSize = size; limits.minimumSize = size
                try? await Task.sleep(for: .seconds(1))
                limits.minimumSize = least
                print("[music-ui] size \(scene?.coordinateSpace.bounds.size ?? .zero) least \(least)")
                continue
            }
            if parts[1].hasSuffix("y"), numbers.count == 3 {
                var view = (scene?.keyWindow ?? scene?.windows.first)?.hitTest(point, with: nil)
                while let under = view, (under as? UIScrollView).map({ $0.contentSize.height > $0.bounds.height }) != true { view = under.superview }
                if let list = view as? UIScrollView { list.setContentOffset(CGPoint(x: list.contentOffset.x, y: numbers[2] - list.adjustedContentInset.top), animated: true) }
                continue
            }
            // `d`: a double click, and where the window's frame goes in the second and a half after it.
            if parts[1].hasSuffix("d") {
                for count in 1 ... 2 {
                    mouse(1, point, count: count, whole: true)
                    try? await Task.sleep(for: .milliseconds(50))
                    mouse(2, point, count: count, whole: true)
                    try? await Task.sleep(for: .milliseconds(60))
                }
                let since = Date()
                while Date().timeIntervalSince(since) < 1.5 {
                    print("[music-ui] window \(String(format: "%.2f", Date().timeIntervalSince(since))) \((appWindow()?.value(forKey: "frame") as? NSValue)?.cgRectValue ?? .zero)")
                    try? await Task.sleep(for: .milliseconds(80))
                }
                continue
            }
            let right = parts[1].hasSuffix("r")
            mouse(right ? 3 : 1, point)
            try? await Task.sleep(for: .milliseconds(80))
            mouse(right ? 4 : 2, point)
        }
    }

    /// `reach`: what VoiceOver finds in the song rows (words, traits, actions) and what the keyboard can go to, into the log.
    private static func reach() {
        guard let window = scene?.keyWindow ?? scene?.windows.first else { return }
        var open: [NSObject] = [window], seen = Set<ObjectIdentifier>(), rows = 0
        while let one = open.popLast(), seen.count < 20_000 {
            guard seen.insert(ObjectIdentifier(one)).inserted else { continue }
            if let name = (one as? UIAccessibilityIdentification)?.accessibilityIdentifier ?? (one.responds(to: Selector(("accessibilityIdentifier"))) ? one.value(forKey: "accessibilityIdentifier") as? String : nil),
               name.contains("song") || name.contains("row"), one.isAccessibilityElement {
                rows += 1
                if rows <= 40 { print("[music-ui] reach \(name): \(one.accessibilityLabel ?? "") traits \(one.accessibilityTraits.rawValue) actions \(one.accessibilityCustomActions?.map(\.name) ?? [])") }
            }
            open += (one.accessibilityElements as? [NSObject] ?? []).reversed()
            let count = one.accessibilityElementCount()
            if one.accessibilityElements == nil, count > 0, count != NSNotFound { open += (0 ..< count).compactMap { one.accessibilityElement(at: $0) as? NSObject }.reversed() }
            if let view = one as? UIView { open += view.subviews.reversed() }
        }
        var focus: [String] = [], boxes: [UIFocusItemContainer] = [window], known = Set<ObjectIdentifier>()
        while let box = boxes.popLast(), known.count < 20_000 {
            guard known.insert(ObjectIdentifier(box)).inserted else { continue }
            for item in box.focusItems(in: CGRect(x: -100_000, y: -100_000, width: 200_000, height: 200_000)) {
                if item.canBecomeFocused { focus.append("\(type(of: item)) \(item.frame.integral)") }
                if let inner = item.focusItemContainer { boxes.append(inner) }
            }
        }
        print("[music-ui] reach rows \(rows), focus \(focus.count)")
        for one in focus.prefix(60) { print("[music-ui] focus \(one)") }
        fflush(stdout)
    }

    private static func appWindow() -> NSObject? {
        let app = (NSClassFromString("NSApplication") as? NSObject.Type)?.value(forKey: "sharedApplication") as? NSObject
        let windows = app?.value(forKey: "windows") as? [NSObject]
        return windows?.first { ($0.value(forKey: "isVisible") as? Bool) == true && NSStringFromClass($0.classForCoder).contains("UINS") } ?? windows?.first
    }

    /// Esc, or a character with the command key.
    private static func key(_ name: String) {
        guard let window = appWindow(), let number = window.value(forKey: "windowNumber") as? Int, let kind = NSClassFromString("NSEvent") else { return }
        let escape = name == "esc", letters = escape ? "\u{1B}" : name
        let codes: [String: UInt16] = ["esc": 53, ",": 43, "f": 3]
        let make = NSSelectorFromString("keyEventWithType:location:modifierFlags:timestamp:windowNumber:context:characters:charactersIgnoringModifiers:isARepeat:keyCode:")
        guard let method = class_getClassMethod(kind, make), let code = codes[name] else { return print("[music-ui] proof key: unknown") }
        typealias Make = @convention(c) (AnyObject, Selector, UInt, CGPoint, UInt, TimeInterval, Int, AnyObject?, NSString, NSString, Bool, UInt16) -> NSObject?
        let app = (NSClassFromString("NSApplication") as? NSObject.Type)?.value(forKey: "sharedApplication") as? NSObject
        for type: UInt in [10, 11] {
            guard let event = unsafeBitCast(method_getImplementation(method), to: Make.self)(
                kind as AnyObject, make, type, .zero, escape ? 0 : 1 << 20, ProcessInfo.processInfo.systemUptime, number, nil,
                letters as NSString, letters as NSString, false, code) else { return }
            guard type == 10 else { continue }
            // To the menu, then to the window: in the background AppKit gives a key to neither by itself. From the run loop, not from
            // inside a task: an exception AppKit catches would tear the task apart.
            let owners = [app?.value(forKey: "mainMenu") as? NSObject, window]
            CFRunLoopPerformBlock(CFRunLoopGetMain(), CFRunLoopMode.commonModes.rawValue) {
                let press = NSSelectorFromString("performKeyEquivalent:")
                typealias Press = @convention(c) (AnyObject, Selector, NSObject) -> Bool
                for owner in owners.compactMap({ $0 }) {
                    guard let method = class_getInstanceMethod(owner.classForCoder, press) else { continue }
                    let taken = unsafeBitCast(method_getImplementation(method), to: Press.self)(owner, press, event)
                    print("[music-ui] proof key \(name) \(owner.classForCoder) \(taken)"); fflush(stdout)
                    if taken { return }
                }
            }
            CFRunLoopWakeUp(CFRunLoopGetMain())
        }
    }

    /// One AppKit mouse event (`NSEvent.EventType`) for the app's own window.
    private static func mouse(_ type: UInt, _ point: CGPoint, count: Int = 1, whole: Bool = false) {
        guard let window = appWindow(), let frame = (window.value(forKey: "frame") as? NSValue)?.cgRectValue, let number = window.value(forKey: "windowNumber") as? Int,
              let kind = NSClassFromString("NSEvent") else { return print("[music-ui] proof click: no window") }
        let make = NSSelectorFromString("mouseEventWithType:location:modifierFlags:timestamp:windowNumber:context:eventNumber:clickCount:pressure:")
        guard let method = class_getClassMethod(kind, make) else { return }
        typealias Make = @convention(c) (AnyObject, Selector, UInt, CGPoint, UInt, TimeInterval, Int, AnyObject?, Int, Int, Float) -> NSObject?
        let event = unsafeBitCast(method_getImplementation(method), to: Make.self)(
            kind as AnyObject, make, type, CGPoint(x: point.x, y: frame.height - point.y), 0, ProcessInfo.processInfo.systemUptime, number, nil, 0,
            type == 5 ? 0 : count, type == 1 || type == 3 ? 1 : 0)
        guard let event else { return }
        // The title bar's own click goes through the window, which shares it out between its bar and the page.
        if whole { window.perform(NSSelectorFromString("sendEvent:"), with: event); return }
        // Straight to the view under the point: the app stays in the background, and there AppKit itself drops a click.
        guard let content = window.value(forKey: "contentView") as? NSObject else { return }
        let hit = NSSelectorFromString("hitTest:")
        typealias Hit = @convention(c) (AnyObject, Selector, CGPoint) -> NSObject?
        guard let method = class_getInstanceMethod(content.classForCoder, hit) else { return }
        let view = unsafeBitCast(method_getImplementation(method), to: Hit.self)(content, hit, CGPoint(x: point.x, y: frame.height - point.y)) ?? content
        let names: [UInt: String] = [1: "mouseDown:", 2: "mouseUp:", 3: "rightMouseDown:", 4: "rightMouseUp:"]
        if let name = names[type] { view.perform(NSSelectorFromString(name), with: event) }
    }
    #endif
}
#endif
