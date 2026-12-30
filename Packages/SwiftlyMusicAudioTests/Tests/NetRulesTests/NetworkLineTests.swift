import Testing

@testable import NetRules

/// Wi-Fi under a VPN stays Wi-Fi (`NetworkLine`).
@Suite struct NetworkLineTests {
    private func line(online: Bool = true, wifi: Bool = false, wired: Bool = false, cellular: Bool = false, expensive: Bool = false) -> NetworkLine {
        .of(online: online, wifi: wifi, wired: wired, cellular: cellular, expensive: expensive)
    }

    @Test func plainWays() {
        #expect(line(wifi: true) == .wifi)
        #expect(line(wired: true) == .wifi)
        #expect(line(cellular: true, expensive: true) == .cellular)
        #expect(line(online: false, wifi: true) == .none)
    }

    /// The tunnel is an interface of its own ("other"): neither Wi-Fi nor mobile is named.
    @Test func aTunnelThatNamesNothing() {
        #expect(line() == .wifi)
        #expect(line(expensive: true) == .cellular, "a VPN over mobile data must not load what waits for Wi-Fi")
    }

    /// Wi-Fi stays Wi-Fi where the system names both, and on somebody's hotspot (as before).
    @Test func wifiWins() {
        #expect(line(wifi: true, cellular: true) == .wifi)
        #expect(line(wifi: true, expensive: true) == .wifi)
    }
}
