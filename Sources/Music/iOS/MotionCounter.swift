#if SWIFTLY_TESTBUILD || SWIFTLY_PROBE || DEBUG
import Observation
import QuartzCore
import SwiftUI
import SwiftlyDesign
import UIKit

/// **Frame counter for test builds**: reads how evenly the frames of one motion arrive on a real device. The page
/// "Bewegung messen" (long press on the version line under Einstellungen) lists the results. Nothing leaves the device,
/// and only the fixed motion name is kept with the numbers.
///
/// **What the numbers mean.** The display link's callbacks only show when the main thread was served. A frame the render
/// server drops later is not seen here, and an animation that runs in the render server can stay smooth while the
/// callbacks are late. The meter has no clock of its own: it reads the clocks that drive the motions (`SwiftlySpringDriver`,
/// `SwiftlyFullRate`), so measuring changes nothing.
@MainActor
enum MotionCounter {
    /// Starts observing. A motion that still runs is closed and stored first.
    static func begin(_ name: String) { MotionMeter.shared.begin(name) }
    /// One motion of a known length (SwiftUI and the system draw it): the full rate is asked for that long.
    static func span(_ name: String, seconds: Double) { MotionMeter.shared.begin(name, limit: seconds) }
    /// Stops and stores one record. Ignored when another motion (or none) is running.
    static func end(_ name: String) { MotionMeter.shared.end(name) }
}

/// One measured motion.
struct MotionRecord: Codable, Identifiable, Sendable {
    var id = UUID()
    let name: String
    let ticks: Int
    /// Nil when fewer than two ticks arrived: there is no time between frames to read.
    let fps: Double?
    let longestMs: Double
    let gapsOver12: Int
    let gapsOver20: Int
    let screenMaxFps: Int
    let lowPower: Bool
    /// `ProcessInfo.ThermalState.rawValue`: 0 nominal, 1 fair, 2 serious, 3 critical.
    let thermal: Int
    let date: Date
}

@MainActor
private final class MotionMeter: NSObject {
    static let shared = MotionMeter()
    /// A motion without an end stops itself after this many seconds.
    private var limit: CFTimeInterval = 2
    private var running = false
    private var run = 0
    private var name = ""
    private var began: CFTimeInterval = 0
    private var first: CFTimeInterval = 0
    private var last: CFTimeInterval = 0
    private var ticks = 0
    private var longest: CFTimeInterval = 0
    private var over12 = 0
    private var over20 = 0

    override private init() {
        super.init()
        // The link pauses in the background; without this the pause would count as one very long frame.
        NotificationCenter.default.addObserver(self, selector: #selector(leftScreen),
                                               name: UIApplication.didEnterBackgroundNotification, object: nil)
    }

    func begin(_ name: String, limit: CFTimeInterval = 2) {
        finish()
        self.limit = limit
        SwiftlySpringDriver.onClock = { [weak self] in self?.tick(at: $0) }
        self.name = name
        began = CACurrentMediaTime()
        first = 0
        last = 0
        ticks = 0
        longest = 0
        over12 = 0
        over20 = 0
        running = true
        run += 1
        let own = run
        // Its clock may stop before the time is up: the record closes anyway.
        DispatchQueue.main.asyncAfter(deadline: .now() + limit + 0.1) { [weak self] in
            if let self, self.run == own { self.finish() }
        }
    }

    func end(_ name: String) {
        guard running, self.name == name else { return }
        finish()
    }

    @objc private func leftScreen() { finish() }

    private func tick(at now: Double) {
        // Two clocks may beat in the same frame; a frame that began before the motion is not part of it.
        guard running, ticks == 0 || now - last > 0.001, now >= began - 0.02 else { return }
        if ticks == 0 {
            first = now
        } else {
            let gap = now - last
            longest = max(longest, gap)
            if gap > 0.0125 { over12 += 1 }
            if gap > 0.020 { over20 += 1 }
        }
        last = now
        ticks += 1
        if now - began >= limit { finish() }
    }

    private func finish() {
        guard running else { return }
        running = false
        SwiftlySpringDriver.onClock = nil
        let elapsed = last - first
        let process = ProcessInfo.processInfo
        MotionLog.shared.add(MotionRecord(
            name: name, ticks: ticks,
            fps: ticks > 1 && elapsed > 0 ? Double(ticks - 1) / elapsed : nil,
            longestMs: longest * 1000, gapsOver12: over12, gapsOver20: over20,
            screenMaxFps: Self.screenMaxFps, lowPower: process.isLowPowerModeEnabled,
            thermal: process.thermalState.rawValue, date: Date()))
    }

    private static var screenMaxFps: Int {
        let scenes = UIApplication.shared.connectedScenes.compactMap { $0 as? UIWindowScene }
        return (scenes.first { $0.activationState == .foregroundActive } ?? scenes.first)?.screen.maximumFramesPerSecond ?? 0
    }
}

/// The last 60 records, oldest first, as JSON in UserDefaults.
@MainActor
@Observable
private final class MotionLog {
    static let shared = MotionLog()
    private static let key = "motion-counter"
    private static let limit = 60
    /// Writes happen here, in order, so storing one motion does not hold up the next.
    @ObservationIgnored private let queue = DispatchQueue(label: "motion-counter", qos: .utility)

    private(set) var records: [MotionRecord]

    private init() {
        records = UserDefaults.standard.data(forKey: Self.key)
            .flatMap { try? JSONDecoder().decode([MotionRecord].self, from: $0) } ?? []
    }

    func add(_ record: MotionRecord) {
        records = (records + [record]).suffix(Self.limit)
        let snapshot = records
        let key = Self.key
        queue.async {
            guard let data = try? JSONEncoder().encode(snapshot) else { return }
            UserDefaults.standard.set(data, forKey: key)
        }
    }

    func reset() {
        records = []
        let key = Self.key
        queue.async { UserDefaults.standard.removeObject(forKey: key) }
    }

    /// One line per motion, the motion measured last on top.
    var summaries: [MotionSummary] {
        var order: [String] = []
        for record in records.reversed() where !order.contains(record.name) { order.append(record.name) }
        return order.map { name in
            let own = records.filter { $0.name == name }
            return MotionSummary(name: name, count: own.count, medianFps: Self.median(own.compactMap(\.fps)),
                                 worstMs: own.map(\.longestMs).max() ?? 0)
        }
    }

    private static func median(_ values: [Double]) -> Double? {
        guard !values.isEmpty else { return nil }
        let sorted = values.sorted()
        let middle = sorted.count / 2
        return sorted.count.isMultiple(of: 2) ? (sorted[middle - 1] + sorted[middle]) / 2 : sorted[middle]
    }
}

private struct MotionSummary: Identifiable {
    let name: String
    let count: Int
    let medianFps: Double?
    let worstMs: Double
    var id: String { name }
}

#if !os(tvOS)
/// "Bewegung messen": the summary per motion, then every record, newest first. The texts are verbatim German on
/// purpose: a page of test builds only does not belong in the translation catalogue the store build ships.
struct MotionCounterPage: View {
    var bottomClearance: CGFloat = 0
    private let log = MotionLog.shared

    var body: some View {
        MusicSubpage(title: "Bewegung messen", bottomClearance: bottomClearance) {
            if log.records.isEmpty {
                SettingGroup(verbatim: "Messungen") {
                    SwiftlyRow(.value, title: Text(verbatim: "Noch nichts gemessen"))
                }
            } else {
                SettingGroup(verbatim: "Zusammenfassung", footer: screenLine) {
                    ForEach(log.summaries) { item in
                        SwiftlyRow(.value, title: Text(verbatim: item.name),
                                   under: Text(verbatim: "\(item.count)-mal gemessen · längstes Bild \(Self.ms(item.worstMs))"),
                                   value: Self.rate(item.medianFps))
                    }
                }
                SettingGroup(verbatim: "Messungen") {
                    ForEach(log.records.reversed()) { record in
                        SwiftlyRow(.value, title: Text(verbatim: record.name), under: Text(verbatim: Self.details(record)),
                                   value: Self.rate(record.fps))
                    }
                }
                SettingGroup {
                    SwiftlyRow(.destructive, symbol: "trash", title: Text(verbatim: "Zurücksetzen"), action: { log.reset() })
                }
            }
        }
    }

    private var screenLine: String? {
        guard let most = log.records.last?.screenMaxFps, most > 0 else { return nil }
        return "Mittlerer Wert je Bewegung. Der Bildschirm kann bis zu \(most) Bilder/s."
    }

    private static func details(_ record: MotionRecord) -> String {
        var parts = ["Längstes Bild \(ms(record.longestMs))",
                     "über 12,5 ms: \(record.gapsOver12)", "über 20 ms: \(record.gapsOver20)"]
        if record.lowPower { parts.append("Stromsparmodus an") }
        if record.thermal >= ProcessInfo.ThermalState.serious.rawValue { parts.append("Gerät heiß") }
        return parts.joined(separator: " · ")
    }

    private static func rate(_ fps: Double?) -> String {
        fps.map { "\(Int($0.rounded())) Bilder/s" } ?? "zu kurz"
    }

    private static func ms(_ value: Double) -> String {
        value.formatted(.number.precision(.fractionLength(1)).locale(Locale(identifier: "de_DE"))) + " ms"
    }
}
#endif
#else
/// Store builds: empty and inlined, so nothing of the frame counter is left.
@MainActor
enum MotionCounter {
    @inline(__always) static func begin(_ name: String) {}
    @inline(__always) static func end(_ name: String) {}
    @inline(__always) static func span(_ name: String, seconds: Double) {}
}
#endif
