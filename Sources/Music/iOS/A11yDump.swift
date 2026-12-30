#if DEBUG
import UIKit

/// Test aid: `-A11yDumpFile <path>` writes, 6 s after launch, the elements VoiceOver would reach: the UIKit accessibility
/// hierarchy of the key window, walked the way VoiceOver walks it (`accessibilityElementsHidden` cuts a subtree,
/// `isAccessibilityElement` is a stop). UI automation (XCUITest) ignores `accessibilityElementsHidden`, so a check of the
/// VoiceOver tree needs this, not the test runner's snapshot.
@MainActor enum A11yDump {
    static func runIfRequested() async {
        guard let path = UserDefaults.standard.string(forKey: "A11yDumpFile") else { return }
        // The test says when: it touches `<path>.go` once the state to read stands.
        while !FileManager.default.fileExists(atPath: path + ".go") { try? await Task.sleep(for: .milliseconds(300)) }
        var lines: [String] = []
        for scene in UIApplication.shared.connectedScenes.compactMap({ $0 as? UIWindowScene }) {
            for window in scene.windows where !window.isHidden {
                walk(window, depth: 0, into: &lines)
            }
        }
        try? lines.joined(separator: "\n").write(toFile: path, atomically: true, encoding: .utf8)
    }

    private static func walk(_ node: NSObject, depth: Int, into lines: inout [String]) {
        guard depth < 60 else { return }
        if node.accessibilityElementsHidden { lines.append(String(repeating: " ", count: depth) + "[hidden subtree] \(type(of: node))"); return }
        /// Also for a frame without an end (`Int` would trap): it must stand in the dump, not end it.
        func whole(_ value: CGFloat) -> String { String(format: "%.0f", value) }
        if node.isAccessibilityElement {
            let frame = node.accessibilityFrame
            lines.append(String(repeating: " ", count: depth) + "\(type(of: node)) label='\(node.accessibilityLabel ?? "")' frame=\(whole(frame.minX)),\(whole(frame.minY)) \(whole(frame.width))x\(whole(frame.height))\(node.accessibilityViewIsModal ? " MODAL" : "")")
            return
        }
        // VoiceOver reads `accessibilityElements` (or the container protocol) of a view; the hosting view of SwiftUI vends
        // its nodes that way and keeps UIKit-backed parts (scroll views) as subviews, so both are walked.
        var children: [NSObject] = []
        if let elements = node.accessibilityElements as? [NSObject] {
            children += elements
        } else {
            let count = node.accessibilityElementCount()
            if count > 0 && count != NSNotFound {
                children += (0..<count).compactMap { node.accessibilityElement(at: $0) as? NSObject }
            }
        }
        if let view = node as? UIView { children += view.subviews }
        if node.accessibilityViewIsModal { lines.append(String(repeating: " ", count: depth) + "[modal container] \(type(of: node))") }
        for child in children { walk(child, depth: depth + 1, into: &lines) }
    }
}
#endif
