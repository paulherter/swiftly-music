/// The TV has no display that changes its rate: the shared player code asks here and nothing happens.
@MainActor
enum SwiftlyFullRate {
    static func hold(for _: Double) {}
}
