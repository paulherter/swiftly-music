#if DEBUG || SWIFTLY_PROBE
import SwiftlyDesign
import QuartzCore
import SwiftlyMusicCore
import UIKit

/// `-ListScript <seconds>` with `-MusicHitchLog 1 -MusicHitchDir <dir>`: the app scrolls the library's songs by itself, down for
/// so long and a quarter of it back up, at the speed of a firm flick. An automated finger asks for the whole accessibility tree
/// before every touch, and that work landed in the frames it was meant to measure (25.12.).
/// `-ListToEnd 1`: only goes to the end of the first long list, fast (the test of a list that learns late of more rows).
@MainActor
final class ListScript: NSObject {
    private var link: CADisplayLink?
    private weak var list: UIScrollView?
    private var speed: CGFloat = 0
    private var last: CFTimeInterval = 0
    private static var running: ListScript?

    static func runIfRequested(select: (Region) -> Void) async {
        let seconds = UserDefaults.standard.double(forKey: "ListScript")
        let session = AppCore.shared.session
        if UserDefaults.standard.bool(forKey: "ListToEnd") {
            let script = ListScript()
            running = script
            while script.longest(from: 5000) == nil {   // Start is long too, but not that long
                try? await Task.sleep(for: .milliseconds(100)) }
            script.list = script.longest(from: 5000)
            return script.go(12_000)
        }
        guard seconds > 0 else { return }
        for _ in 0 ..< 100 where !session.isSignedIn { try? await Task.sleep(for: .milliseconds(200)) }
        try? await Task.sleep(for: .seconds(5))
        // `-ListScriptPlace start|albums|search|page`: another page than the library's songs; `page`: the one `-MusicProofRoute` opened.
        // `all`: the library as it opens, everything mixed.
        let place = UserDefaults.standard.string(forKey: "ListScriptPlace")
        if place == "search" {
            select(.search)
            try? await Task.sleep(for: .seconds(4))
        } else if place == "page" {
            try? await Task.sleep(for: .seconds(4))
        } else if place != "start" {
            select(.library)
            try? await Task.sleep(for: .seconds(4))
            if place != "all" { session.libraryModel().toggle(place == "albums" ? .albums : .songs) }
            try? await Task.sleep(for: .seconds(5))
        }
        let script = ListScript()
        running = script
        // In a wide window the sidebar is a long list too: the page is the wide one on top (27.12., the sidebar had been measured).
        guard let list = script.page() ?? script.longest(from: place == "start" ? 600 : 1500) else { return MusicHitchLog.mark("no list") }
        script.list = list
        #if targetEnvironment(macCatalyst)
        if UserDefaults.standard.bool(forKey: "ListScriptWheel") { return await TrackpadScript.run(list, seconds: seconds) }
        #endif
        MusicHitchLog.mark("rest"); try? await Task.sleep(for: .seconds(3))
        MusicHitchLog.mark("down"); script.go(3000); try? await Task.sleep(for: .seconds(seconds))
        MusicHitchLog.mark("up \(Int(list.contentSize.height))"); script.go(-3000); try? await Task.sleep(for: .seconds(seconds / 4))
        script.link?.invalidate()
        MusicHitchLog.mark("end")
    }

    private func go(_ speed: CGFloat) {
        self.speed = speed
        guard link == nil else { return }
        let link = CADisplayLink(target: self, selector: #selector(step(_:)))
        link.add(to: .main, forMode: .common)
        self.link = link
    }

    @objc private func step(_ link: CADisplayLink) {
        defer { last = link.timestamp }
        guard let list, last > 0 else { return }
        // A late frame does not jump further: the way per frame stays that of a calm list.
        let way = speed * CGFloat(min(link.timestamp - last, 0.02))
        let end = max(list.contentSize.height - list.bounds.height + list.adjustedContentInset.bottom, 0)
        list.contentOffset.y = min(max(list.contentOffset.y + way, 0), end)
    }

    /// The wide window's page: the last long scroll view that fills more than half of the window; `nil` on a phone.
    private func page() -> UIScrollView? {
        guard let window = UIApplication.shared.connectedScenes.compactMap({ ($0 as? UIWindowScene)?.keyWindow }).first, window.bounds.width > 700 else { return nil }
        var hit = window.hitTest(CGPoint(x: window.bounds.width * 0.55, y: window.bounds.height * 0.45), with: nil)
        while let view = hit {
            if let scroll = view as? UIScrollView, scroll.contentSize.height > scroll.bounds.height + 1 { return scroll }
            hit = view.superview
        }
        return nil
    }

    private func longest(from least: CGFloat = 1500) -> UIScrollView? {
        var found: UIScrollView?
        var open: [UIView] = UIApplication.shared.connectedScenes.compactMap { ($0 as? UIWindowScene)?.keyWindow }
        while let view = open.popLast() {
            if let scroll = view as? UIScrollView, scroll.window != nil, scroll.contentSize.height > found?.contentSize.height ?? least { found = scroll }
            open.append(contentsOf: view.subviews)
        }
        return found
    }
}

#if targetEnvironment(macCatalyst)
/// `-ListScriptWheel 1`: the same way as `ListScript`, but as two fingers on a trackpad do it: scroll events with the finger's phase and
/// then with momentum, 125 a second, posted into the app's own queue from a thread of its own, so a busy app finds them waiting as it
/// does with a real trackpad. (Handed over on the main thread, UIKit's `_nextScrollGestureDelta:wait:` waited 100 ms at every start of a
/// touch for an event that thread itself was to send, 27.12.) `contentOffset` alone is the scroll bar's way: no pan, no pointer over
/// moving tiles, no deceleration. The Mac's own pointer stays where it is.
enum TrackpadScript {
    /// `-ListScriptPointer "x,y"`: where the pointer stands, in points of the window; default: over the page's tiles.
    @MainActor static func run(_ list: UIScrollView, seconds: Double) async {
        guard let app = (NSClassFromString("NSApplication") as? NSObject.Type)?.value(forKey: "sharedApplication") as? NSObject,
              let window = (app.value(forKey: "windows") as? [NSObject])?.first(where: {
                  ($0.value(forKey: "isVisible") as? Bool) == true && NSStringFromClass($0.classForCoder).contains("UINS") }),
              let frame = (window.value(forKey: "frame") as? NSValue)?.cgRectValue, let number = window.value(forKey: "windowNumber") as? Int
        else { return MusicHitchLog.mark("no window") }
        let told = UserDefaults.standard.string(forKey: "ListScriptPointer")?.split(separator: ",").compactMap { Double($0) } ?? []
        let point = told.count == 2 ? CGPoint(x: told[0], y: told[1]) : CGPoint(x: frame.width * 0.55, y: frame.height * 0.45)
        nonisolated(unsafe) let to = app
        let pointer = UserDefaults.standard.bool(forKey: "ListScriptHover")
        // `-ListScriptStill 1`: the pointer comes onto the page once and is never told again; what follows is UIKit's own.
        let still = UserDefaults.standard.bool(forKey: "ListScriptStill")
        if pointer { believeActive(app, window) }
        nonisolated(unsafe) let input = inputView(window)
        note("window \(Int(frame.width))x\(Int(frame.height)) list \(Int(list.contentSize.width))x\(Int(list.contentSize.height))")
        // Every pass of the main run loop over 20 ms, with its end: is the app busy, or does nobody ask it for a frame?
        nonisolated(unsafe) var woke = CACurrentMediaTime()
        let busy = CFRunLoopObserverCreateWithHandler(nil, CFRunLoopActivity([.afterWaiting, .beforeWaiting]).rawValue, true, 10_000_000) { _, what in
            let now = CACurrentMediaTime()
            if what == .afterWaiting { woke = now } else if now - woke > 0.02 { note(String(format: "%.4f busy %.0f ms", Date().timeIntervalSince1970, (now - woke) * 1000)) }
        }
        CFRunLoopAddObserver(CFRunLoopGetMain(), busy, .commonModes)
        defer { CFRunLoopRemoveObserver(CFRunLoopGetMain(), busy, .commonModes) }
        MusicHitchLog.mark("rest"); try? await Task.sleep(for: .seconds(2))
        for (name, sign) in [("finger", -1.0), ("back", 1.0)] {
            let from = list.contentOffset.y
            MusicHitchLog.mark("\(name) \(Int(from))")
            let flicks = Int(name == "back" ? max(seconds / 2, 1) : seconds)
            await withCheckedContinuation { (done: CheckedContinuation<Void, Never>) in
                Thread.detachNewThread {
                    var clock = CACurrentMediaTime()
                    var count = 0
                    func send(_ way: Double, _ phase: Int64, _ momentum: Int64) {
                        // The tiles run under a pointer that stands still; told again now and then, as the system does while a page scrolls.
                        if pointer, count == 0 || (count % 4 == 0 && !still), let event = moved(number, CGPoint(x: point.x + (count % 8 == 0 ? 0.5 : 0), y: frame.height - point.y)) {
                            nonisolated(unsafe) let event = event, first = count == 0
                            DispatchQueue.main.async { if first { hand(event, "mouseEntered:", input) }; hand(event, "mouseMoved:", input) }
                        }
                        count += 1
                        if let event = wheel(sign * way, phase, momentum, number, point) { post(event, to) }
                        if momentum == 0, let event = wheel(sign * way, phase, 0, number, point, gesture: true) { post(event, to) }
                        clock += 0.008
                        let left = clock - CACurrentMediaTime()
                        if left > 0 { usleep(UInt32(left * 1_000_000)) }
                    }
                    // `-ListScriptStroke 1`: as the Player is measured, 360 points down and up again at 720 a second, over rows already there.
                    // The way back begins downwards too: upwards it only pulled at the top edge of the page.
                    if UserDefaults.standard.bool(forKey: "ListScriptStroke") {
                        send(-sign * 6, 1, 0)
                        for step in 0 ..< flicks * 120 { send(-sign * (step / 60 % 2 == 0 ? 6 : -6), 2, 0) }
                        send(0, 4, 0)
                        return done.resume()
                    }
                    // A flick a second: 0.25 s under the fingers, 0.75 s of momentum that dies away.
                    let rest = UserDefaults.standard.integer(forKey: "ListScriptRest")
                    for turn in 0 ..< flicks {
                        // `-ListScriptRest 200`: as on a real trackpad, a moment without events, then the fingers lie down before they move.
                        if rest > 0 {
                            usleep(UInt32(rest) * 1000); clock = CACurrentMediaTime()
                            send(0, 128, 0)
                        }
                        send(4, 1, 0)
                        for _ in 0 ..< 30 { send(24, 2, 0) }
                        send(0, 4, 0)
                        send(24, 0, 1)
                        for step in 0 ..< 90 { send(24 * pow(0.965, Double(step)), 0, 2) }
                        if turn < flicks - 1 { send(0, 0, 3) }
                    }
                    // The last one rolls out as the system lets it: ever smaller steps until nothing is left.
                    for step in 0 ..< 60 { send(pow(0.95, Double(step)), 0, 2) }
                    send(0, 0, 3)
                    done.resume()
                }
            }
            note("\(name) moved \(Int(abs(list.contentOffset.y - from))) hovers \(ListScriptCount.hovers)")
        }
        MusicHitchLog.mark("end \(Int(list.contentOffset.y))")
        // `-ListScriptAfter click|right|late|nudge` (`late`: a right click two seconds on): what the pointer does 0.1 s after the last event, while the page has only just stopped.
        let before = ListScriptCount.hovers, after = UserDefaults.standard.string(forKey: "ListScriptAfter")
        try? await Task.sleep(for: .milliseconds(100))
        func press(_ down: UInt, _ up: UInt, _ names: (String, String)) async {
            let place = CGPoint(x: point.x, y: frame.height - point.y)
            if let event = moved(number, place, kind: down) { hand(event, names.0, input) }
            try? await Task.sleep(for: .milliseconds(60))
            if let event = moved(number, place, kind: up) { hand(event, names.1, input) }
        }
        switch after {
        case "click": await press(1, 2, ("mouseDown:", "mouseUp:"))
        case "right": await press(3, 4, ("rightMouseDown:", "rightMouseUp:"))
        case "late": try? await Task.sleep(for: .seconds(2)); await press(3, 4, ("rightMouseDown:", "rightMouseUp:"))
        case "nudge": if let event = moved(number, CGPoint(x: point.x + 1, y: frame.height - point.y)) { hand(event, "mouseMoved:", input) }
        default: break
        }
        for wait in [200, 300, 900] {
            try? await Task.sleep(for: .milliseconds(wait))
            note("at rest: hovers +\(ListScriptCount.hovers - before)")
        }
        guard after != nil, let own = list.window ?? UIApplication.shared.connectedScenes.compactMap({ ($0 as? UIWindowScene)?.keyWindow }).first else { return }
        let picture = UIGraphicsImageRenderer(bounds: own.bounds).pngData { _ in own.drawHierarchy(in: own.bounds, afterScreenUpdates: false) }
        try? picture.write(to: URL(fileURLWithPath: (UserDefaults.standard.string(forKey: "MusicHitchDir") ?? NSTemporaryDirectory()) + "/after.png"))
        note("pictured")
    }

    nonisolated(unsafe) private static let graphics = dlopen("/System/Library/Frameworks/CoreGraphics.framework/CoreGraphics", RTLD_NOW)
    private static func symbol<T>(_ name: String, as type: T.Type) -> T? { dlsym(graphics, name).map { unsafeBitCast($0, to: type) } }

    /// One AppKit scroll event for the window, or `nil`. `gesture`: the finer event a trackpad sends beside each one while fingers lie on it.
    /// UIKit waits for it at the start of a scroll, up to 0.1 s: without it every flick begins with a stall no trackpad has.
    private static func wheel(_ way: Double, _ phase: Int64, _ momentum: Int64, _ window: Int, _ point: CGPoint, gesture: Bool = false) -> NSObject? {
        typealias New = @convention(c) (AnyObject?, UInt32, UInt32, Int32, Int32, Int32) -> Unmanaged<AnyObject>?
        typealias SetInt = @convention(c) (AnyObject, UInt32, Int64) -> Void
        typealias SetDouble = @convention(c) (AnyObject, UInt32, Double) -> Void
        typealias SetPlace = @convention(c) (AnyObject, CGPoint) -> Void
        guard let event = symbol("CGEventCreateScrollWheelEvent2", as: New.self)?(nil, 0, 1, Int32(way.rounded()), 0, 0)?.takeRetainedValue(),
              let int = symbol("CGEventSetIntegerValueField", as: SetInt.self), let double = symbol("CGEventSetDoubleValueField", as: SetDouble.self)
        else { return nil }
        if gesture {
            typealias SetKind = @convention(c) (AnyObject, UInt32) -> Void
            symbol("CGEventSetType", as: SetKind.self)?(event, 29)
            int(event, 110, 6)     // a scroll among the gestures
            double(event, 118, 0); double(event, 119, way)
            int(event, 132, phase)
        }
        int(event, 88, 1)          // continuous: a trackpad, no wheel with notches
        double(event, 93, way / 10)
        int(event, 96, Int64(way.rounded()))
        int(event, 99, phase)
        int(event, 123, momentum)
        for field in [51, 91, 92] as [UInt32] { int(event, field, Int64(window)) }
        // With a window named, AppKit reads the place in it from here, counted from its top left corner.
        symbol("CGEventSetWindowLocation", as: SetPlace.self)?(event, point)
        let make = NSSelectorFromString("eventWithCGEvent:")
        guard let kind = NSClassFromString("NSEvent"), let method = class_getClassMethod(kind, make) else { return nil }
        typealias Make = @convention(c) (AnyObject, Selector, AnyObject) -> NSObject?
        return unsafeBitCast(method_getImplementation(method), to: Make.self)(kind as AnyObject, make, event)
    }

    /// The view UIKit hears AppKit's events through. A window behind others drops the pointer's before they get there.
    @MainActor private static func inputView(_ window: NSObject) -> NSObject? {
        var open = [window.value(forKey: "contentView") as? NSObject].compactMap { $0 }
        while let view = open.popLast() {
            if NSStringFromClass(view.classForCoder).contains("UINSInputView") { return view }
            open.append(contentsOf: view.value(forKey: "subviews") as? [NSObject] ?? [])
        }
        note("no input view")
        return nil
    }

    private static func hand(_ event: NSObject, _ action: String, _ view: NSObject?) {
        let action = NSSelectorFromString(action)
        guard let view, let method = class_getInstanceMethod(object_getClass(view), action) else { return }
        typealias Run = @convention(c) (AnyObject, Selector, AnyObject) -> Void
        unsafeBitCast(method_getImplementation(method), to: Run.self)(view, action, event)
    }

    /// Nobody is told of a pointer in a window behind others. This app alone, in its own process, takes itself for the one in front;
    /// on the Mac nothing changes, and no other app loses its place.
    @MainActor private static func believeActive(_ app: NSObject, _ window: NSObject) {
        let yes = imp_implementationWithBlock({ _ in true } as @convention(block) (AnyObject) -> Bool)
        for (object, names) in [(app, ["isActive"]), (window, ["isKeyWindow", "isMainWindow", "acceptsMouseMovedEvents"])] {
            for name in names {
                guard let kind = object_getClass(object), let method = class_getInstanceMethod(kind, NSSelectorFromString(name)) else { note("no \(name)"); continue }
                class_replaceMethod(kind, NSSelectorFromString(name), yes, method_getTypeEncoding(method))
            }
        }
    }

    /// The pointer inside the window, counted from its lower left corner.
    private static func moved(_ window: Int, _ point: CGPoint, kind type: UInt = 5) -> NSObject? {
        let make = NSSelectorFromString("mouseEventWithType:location:modifierFlags:timestamp:windowNumber:context:eventNumber:clickCount:pressure:")
        guard let kind = NSClassFromString("NSEvent"), let method = class_getClassMethod(kind, make) else { return nil }
        typealias Make = @convention(c) (AnyObject, Selector, UInt, CGPoint, UInt, TimeInterval, Int, AnyObject?, Int, Int, Float) -> NSObject?
        return unsafeBitCast(method_getImplementation(method), to: Make.self)(
            kind as AnyObject, make, type, point, 0, ProcessInfo.processInfo.systemUptime, window, nil, 0, type == 5 ? 0 : 1, type == 5 ? 0 : 1)
    }

    private static func post(_ event: NSObject, _ app: NSObject) {
        let post = NSSelectorFromString("postEvent:atStart:")
        guard let method = class_getInstanceMethod(object_getClass(app), post) else { return }
        typealias Post = @convention(c) (AnyObject, Selector, AnyObject, Bool) -> Void
        unsafeBitCast(method_getImplementation(method), to: Post.self)(app, post, event, false)
    }

    /// Beside the marks, line by line: the run ends with a kill, and what stands in the output's buffer goes with it.
    private static func note(_ line: String) {
        let path = (UserDefaults.standard.string(forKey: "MusicHitchDir") ?? NSTemporaryDirectory()) + "/pad.txt"
        if !FileManager.default.fileExists(atPath: path) { FileManager.default.createFile(atPath: path, contents: nil) }
        guard let file = FileHandle(forWritingAtPath: path) else { return }
        file.seekToEndOfFile(); file.write(Data((line + "\n").utf8)); try? file.close()
    }
}
#endif

/// How often the pointer came on or off a tile while a script ran.
@MainActor
enum ListScriptCount { static var hovers = 0 }
#endif
