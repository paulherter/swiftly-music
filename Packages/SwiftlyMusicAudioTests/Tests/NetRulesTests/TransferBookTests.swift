import Foundation
import Testing

@testable import NetRules

/// What the core hears of its downloads (`TransferBook`), above all when iOS ended the app and wakes it again.
@Suite struct TransferBookTests {
    /// A core that writes down what it is told, and which transfers were stopped.
    private final class Ear: @unchecked Sendable {
        var heard: [TransferBook.Report] = []
        var stopped: [UInt64] = []
        lazy var book = TransferBook { [unowned self] in heard.append($0) }

        func old(_ transfer: UInt64, _ path: String) -> Bool {
            book.takeOver(transfer, path: path) { [unowned self] in stopped.append(transfer) }
        }

        func load(_ transfer: UInt64, _ path: String) -> Bool {
            book.open(transfer, path: path)
            return book.goesOn(transfer) { [unowned self] in stopped.append(transfer) }
        }
    }

    private func live(_ transfer: UInt64, _ path: String) -> TransferBook.Live { .init(transfer: transfer, path: path) }

    @Test func whatStillRunsIsToldBeforeTheFolder() {
        let ear = Ear()
        #expect(ear.old(8, "m/b") && ear.old(7, "m/a"))
        ear.book.list { [.init(name: "c", size: 3)] }
        #expect(ear.heard == [.alive([live(7, "m/a"), live(8, "m/b")]), .listed([.init(name: "c", size: 3)])])
        #expect(ear.stopped.isEmpty, "nothing is cancelled at the start")
        ear.book.land(7, path: "m/a") { 10 }
        #expect(ear.heard.last == .finished(transfer: 7, size: 10))
    }

    /// iOS woke the app for a song that is done: its report comes before the core has asked for the folder.
    @Test func aSongDoneBeforeTheListIsInTheFolderOnly() {
        let ear = Ear()
        #expect(ear.old(7, "m/a") && ear.old(8, "m/b"))
        ear.book.land(7, path: "m/a") { 10 }
        ear.book.list { [.init(name: "a", size: 10)] }
        #expect(ear.heard == [.finished(transfer: 7, size: 10), .alive([live(8, "m/b")]), .listed([.init(name: "a", size: 10)])])
    }

    /// The same before the system has even said what runs.
    @Test func aSongDoneBeforeTheTakeOverIsNotTakenOver() {
        let ear = Ear()
        ear.book.land(7, path: "m/a") { 10 }
        #expect(!ear.old(7, "m/a"))
        ear.book.list { [] }
        #expect(ear.heard == [.finished(transfer: 7, size: 10), .alive([]), .listed([])])
    }

    /// The core asked for the song anew before the old file came: one file, one report, no second load.
    @Test func anOldFileServesTheNewRequest() {
        let ear = Ear()
        ear.book.list { [] }
        #expect(ear.load(20, "m/a"))
        ear.book.land(7, path: "m/a") { 10 }
        #expect(ear.heard.last == .finished(transfer: 20, size: 10))
        #expect(ear.stopped == [20])
        let count = ear.heard.count
        ear.book.fail(20, permanent: false)   // the system's word about the stopped one
        ear.book.land(20, path: "m/a") { Issue.record("a second file must not land"); return 1 }
        #expect(ear.heard.count == count)
    }

    @Test func theEndIsSaidOnce() {
        let ear = Ear()
        #expect(ear.load(1, "m/a"))
        ear.book.fail(1, permanent: true)
        ear.book.fail(1, permanent: false)
        ear.book.land(1, path: "m/a") { 5 }
        #expect(ear.heard == [.failed(transfer: 1, permanent: true)])
    }

    @Test func aFileThatDoesNotLandIsAFailure() {
        let ear = Ear()
        #expect(ear.load(1, "m/a"))
        ear.book.land(1, path: "m/a") { nil }
        #expect(ear.heard == [.failed(transfer: 1, permanent: false)])
    }

    @Test func aCancelIsQuietAndNothingLands() {
        let ear = Ear()
        #expect(ear.old(7, "m/a"))
        ear.book.cancel(7)
        #expect(ear.stopped == [7])
        ear.book.fail(7, permanent: false)
        ear.book.land(7, path: "m/a") { Issue.record("a cancelled file must not land"); return 1 }
        #expect(ear.heard.isEmpty)
    }

    /// Cancelled while its way was asked for: the question ends and no transfer starts.
    @Test func aCancelEndsTheQuestion() {
        let ear = Ear()
        ear.book.open(1, path: "m/a")
        ear.book.asks(1) { ear.stopped.append(1) }
        ear.book.cancel(1)
        #expect(ear.stopped == [1])
        #expect(!ear.book.goesOn(1) {})
        ear.book.asks(1) { ear.stopped.append(100) }
        #expect(ear.stopped == [1, 100], "a question that was not known yet ends too")
    }

    /// The answer came before the question was noted: the transfer keeps its own way to stop.
    @Test func aLateQuestionDoesNotReplaceTheTransfer() {
        let ear = Ear()
        #expect(ear.load(1, "m/a"))
        ear.book.asks(1) { ear.stopped.append(100) }
        ear.book.cancel(1)
        #expect(ear.stopped == [1])
    }

    @Test func signingOutEndsEverything() {
        let ear = Ear()
        #expect(ear.old(7, "m/a") && ear.load(8, "m/b"))
        ear.book.open(9, path: "m/c")
        ear.book.close()
        #expect(ear.stopped.sorted() == [7, 8])
        #expect(!ear.book.goesOn(9) {}, "a way answered after the sign-out starts nothing")
        ear.book.land(7, path: "m/a") { Issue.record("nothing lands without an account"); return 1 }
        ear.book.land(5, path: "m/e") { Issue.record("nor what was not known"); return 1 }
        ear.book.fail(8, permanent: false)
        #expect(!ear.old(6, "m/f"))
        #expect(ear.heard.isEmpty)
        // The next account asks for its folder first.
        ear.book.list { [] }
        #expect(ear.load(30, "n/a"))
        ear.book.land(30, path: "n/a") { 2 }
        #expect(ear.heard == [.alive([]), .listed([]), .finished(transfer: 30, size: 2)])
    }

    /// Another account: the core is told of the first one's transfers and cancels them itself.
    @Test func anotherAccountHearsOfTheRest() {
        let ear = Ear()
        #expect(ear.load(1, "m/a"))
        ear.book.list { [] }
        #expect(ear.heard.first == .alive([live(1, "m/a")]))
    }

    @Test func aFolderThatCannotBeReadGetsNoAnswer() {
        let ear = Ear()
        #expect(ear.old(7, "m/a"))
        ear.book.list { nil }
        #expect(ear.heard.isEmpty)
    }

    @Test func progressComesAtMostFourTimesASecond() {
        let ear = Ear(), start = Date(timeIntervalSince1970: 0)
        #expect(ear.load(1, "m/a"))
        ear.book.progress(1, done: 1, total: nil, now: start)
        ear.book.progress(1, done: 2, total: nil, now: start.addingTimeInterval(0.1))
        ear.book.progress(1, done: 3, total: 9, now: start.addingTimeInterval(0.3))
        ear.book.progress(2, done: 3, total: 9, now: start)
        #expect(ear.heard == [.progress(transfer: 1, done: 1, total: nil), .progress(transfer: 1, done: 3, total: 9)])
    }

    /// Reports and the list come from different threads: a song is in the folder or in the list of what runs, never lost.
    @Test func theListAndAnEndNeverMissEachOther() async {
        for _ in 0..<200 {
            let ear = Ear()
            #expect(ear.old(7, "m/a"))
            nonisolated(unsafe) var onDisk = false   // only touched under the book's lock
            let book = ear.book
            await withTaskGroup(of: Void.self) { group in
                group.addTask { book.land(7, path: "m/a") { onDisk = true; return 1 } }
                group.addTask { book.list { onDisk ? [.init(name: "a", size: 1)] : [] } }
            }
            let end = ear.heard.firstIndex(of: .finished(transfer: 7, size: 1))
            let alive = ear.heard.firstIndex(of: .alive([live(7, "m/a")]))
            if let alive { #expect(end! > alive) } else { #expect(ear.heard.contains(.listed([.init(name: "a", size: 1)]))) }
        }
    }
}
