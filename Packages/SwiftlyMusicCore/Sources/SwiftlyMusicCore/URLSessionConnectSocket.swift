import Foundation

/// The web socket line the core's Connect asks for (`ConnectSocket`), over `URLSessionWebSocketTask`.
/// Messages and a lost line go back to the view model (`socketMessage`, `socketLost`); the model is set after
/// the view model exists (the view model takes the socket when it is made).
final class URLSessionConnectSocket: ConnectSocket, @unchecked Sendable {
    private let lock = NSLock()
    private var task: URLSessionWebSocketTask?
    private var generation = 0
    private weak var vm: ConnectVm?
    private let session = URLSession(configuration: .ephemeral)

    func bind(_ vm: ConnectVm) {
        lock.lock()
        self.vm = vm
        lock.unlock()
    }

    func connectTo(url: String) {
        guard let address = URL(string: url) else {
            lost(generation: current())
            return
        }
        lock.lock()
        task?.cancel(with: .goingAway, reason: nil)
        generation += 1
        let mine = generation
        var request = URLRequest(url: address)
        for header in ownHeadersFor(url: url) {
            request.setValue(header.value, forHTTPHeaderField: header.name)
            AddressAccess.ownHeader(header.name, header.value)
        }
        let task = session.webSocketTask(with: request)
        // Another server gets neither the sign-in nor the own headers.
        task.delegate = RedirectGuard()
        self.task = task
        lock.unlock()
        task.resume()
        receive(task, generation: mine)
    }

    func close() {
        lock.lock()
        generation += 1
        let old = task
        task = nil
        lock.unlock()
        old?.cancel(with: .goingAway, reason: nil)
    }

    func send(text: String) {
        lock.lock()
        let task = task
        lock.unlock()
        task?.send(.string(text)) { _ in }
    }

    private func current() -> Int {
        lock.lock()
        defer { lock.unlock() }
        return generation
    }

    private func receive(_ task: URLSessionWebSocketTask, generation: Int) {
        task.receive { [weak self] result in
            guard let self, self.current() == generation else { return }
            switch result {
            case .success(let message):
                switch message {
                case .string(let text): self.target()?.socketMessage(text: text)
                case .data(let data): if let text = String(data: data, encoding: .utf8) { self.target()?.socketMessage(text: text) }
                @unknown default: break
                }
                self.receive(task, generation: generation)
            case .failure:
                self.lost(generation: generation)
            }
        }
    }

    private func lost(generation: Int) {
        guard current() == generation else { return }
        target()?.socketLost()
    }

    private func target() -> ConnectVm? {
        lock.lock()
        defer { lock.unlock() }
        return vm
    }
}
