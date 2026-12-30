#if DEBUG || SWIFTLY_PROBE
import Darwin
import Foundation
import QuartzCore

/// **Poor man's profiler for one hitch, DEBUG only.** A run-loop observer notes when the main thread wakes and when it
/// goes back to sleep; a watchdog thread looks every 4 ms, and while one main pass has run for more than 20 ms it
/// stops the main thread for a moment, walks its frame pointers and writes the stack to the probe file
/// (`stall busy=<ms> <symbol+offset> <symbol+offset> …`, innermost first). Started by the pane driver (`SheetScript`).
enum MainStallWatch {
    private nonisolated(unsafe) static var busySince = 0.0
    private nonisolated(unsafe) static var started = false

    @MainActor static func start() {
        guard !started else { return }
        started = true
        let main = pthread_mach_thread_np(pthread_self())
        let activities = CFRunLoopActivity.afterWaiting.rawValue | CFRunLoopActivity.beforeWaiting.rawValue
        let observer = CFRunLoopObserverCreateWithHandler(nil, activities, true, 0) { _, activity in
            busySince = activity == .afterWaiting ? CACurrentMediaTime() : 0
        }
        CFRunLoopAddObserver(CFRunLoopGetMain(), observer, .commonModes)
        SheetProbe.write("mark stallwatch start")
        Thread.detachNewThread {
            var beats = 0
            while true {
                beats += 1
                if beats % 250 == 0 { SheetProbe.write("mark stallwatch beat busy=\(busySince)") }
                usleep(4000)
                let since = busySince
                guard since > 0, CACurrentMediaTime() - since > 0.020 else { continue }
                let pcs = capture(main)
                let busy = (CACurrentMediaTime() - since) * 1000
                let names = pcs.map { pc -> String in
                    var info = Dl_info()
                    guard dladdr(UnsafeRawPointer(bitPattern: pc), &info) != 0, let sname = info.dli_sname else { return String(pc, radix: 16) }
                    return String(cString: sname) + "+" + String(pc - UInt(bitPattern: info.dli_saddr))
                }
                SheetProbe.write("stall busy=\(Int(busy)) " + names.joined(separator: " "))
            }
        }
    }

    /// The program counter and the return addresses of the main thread, stopped for the walk only (no allocation, no locks).
    private static func capture(_ thread: mach_port_t) -> [UInt] {
        var out = [UInt](repeating: 0, count: 64)
        var n = 0
        guard thread_suspend(thread) == KERN_SUCCESS else { return [] }
        var state = arm_thread_state64_t()
        var count = mach_msg_type_number_t(MemoryLayout<arm_thread_state64_t>.size / MemoryLayout<UInt32>.size)
        let ok = withUnsafeMutablePointer(to: &state) {
            $0.withMemoryRebound(to: natural_t.self, capacity: Int(count)) { thread_get_state(thread, ARM_THREAD_STATE64, $0, &count) }
        }
        if ok == KERN_SUCCESS {
            out[0] = UInt(state.__pc); n = 1
            out[1] = UInt(state.__lr); n = 2
            var fp = UInt(state.__fp)
            while n < out.count, fp != 0, fp % 8 == 0, fp > 0x1000 {
                let frame = UnsafePointer<UInt>(bitPattern: fp)!
                let ret = frame[1]
                let next = frame[0]
                if ret == 0 { break }
                out[n] = ret; n += 1
                if next <= fp { break }
                fp = next
            }
        }
        thread_resume(thread)
        return Array(out[0 ..< n])
    }
}
#endif
