import Foundation
import Testing

@testable import NetRules

/// What a call without a connection means while an address is being checked (`SignInWait`).
@Suite struct SignInWaitTests {
    private let server = URL(string: "http://192.168.1.20:4533/rest/ping")!

    private func waiting(for address: String = "192.168.1.20:4533") -> SignInWait {
        let wait = SignInWait(patience: .seconds(5))
        wait.begin(address)
        return wait
    }

    @Test func nobodyThereIsNotNoNetwork() async {
        let wait = waiting()
        wait.network(true)
        // Not `cannotConnectToHost`: after that code the core asks the same name over plain http.
        #expect(await wait.overdue(server) == .cannotFindHost)
        wait.network(false)
        #expect(await wait.overdue(server) == .notConnectedToInternet)
    }

    @Test func otherCallsKeepTheirAnswer() async {
        let wait = waiting()
        #expect(await wait.overdue(URL(string: "https://elsewhere.example/ping")!) == .notConnectedToInternet)
        wait.end()
        #expect(await wait.overdue(server) == .notConnectedToInternet)
    }

    /// The local-network question stands: nothing is decided until it is gone, then the address is asked once more, only once.
    @Test func theSystemsQuestionIsWaitedFor() async throws {
        let wait = waiting()
        wait.network(true)
        wait.cover(true)
        let answer = Task { await (code: wait.overdue(server), at: ContinuousClock.now) }
        try await Task.sleep(for: .milliseconds(400))
        let gone = ContinuousClock.now
        wait.cover(false)
        let (code, at) = await answer.value
        #expect(code == nil)
        #expect(at >= gone)
        #expect(await wait.overdue(server) == .cannotFindHost)
    }

    /// Answered within the grace time: the question is gone already, the address is asked once more all the same.
    @Test func aQuickAnswerCountsToo() async {
        let wait = waiting()
        wait.cover(true)
        wait.cover(false)
        #expect(await wait.overdue(server) == nil)
    }

    @Test func aQuestionNobodyAnswersEnds() async {
        let wait = SignInWait(patience: .milliseconds(200))
        wait.begin("nas.local")
        wait.cover(true)
        #expect(await wait.overdue(URL(string: "http://nas.local/ping")!) == .notConnectedToInternet)
    }

    @Test(arguments: [
        ("music.example.com", "music.example.com"), (" https://Music.Example.com/base ", "music.example.com"),
        ("192.168.1.20:4533", "192.168.1.20"), ("http://[fe80::1]:4533", "fe80::1"),
    ]) func hostsAsTyped(address: String, host: String) {
        #expect(SignInWait.host(of: address) == host)
    }

    @Test func nothingTyped() { #expect(SignInWait.host(of: "  ") == nil) }
}
