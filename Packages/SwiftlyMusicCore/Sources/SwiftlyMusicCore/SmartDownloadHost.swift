import Foundation

/// **The one transfer path of Music's downloads.** Runs the core's `DownloadCommand`s over a background
/// `URLSession`: a file is loaded to the path the core named (relative to the app's data folder), then the core is
/// told how it went. No second writer: the host never decides what is loaded or kept, and it never touches a file the
/// core did not name. Manual downloads (albums, playlists) have to go through the same core manager and therefore this host.
///
/// A transfer is told apart by its `taskDescription` (`<transfer>\t<path>`), so a task that outlives the process still
/// carries what the core asked for. What the system still loads at start goes on: the core hears of it right before the
/// list of its folder (`TransferBook.list`), keeps what it still wants and cancels the rest.
final class SmartDownloadHost: NSObject, URLSessionDownloadDelegate, @unchecked Sendable {
    static let sessionId = "de.paulherter.swiftly.music.smart-downloads"

    private let root: URL
    private let book: TransferBook
    private let awake = StayAwake()
    private let lock = NSLock()
    private var ready = false
    private var backlog: [DownloadCommand] = []
    private let rest = DownloadRest()
    /// So many ways are asked for at once: in the background fifty songs come together, and a server may refuse such a rush.
    private let turns = Turns(5)

    private lazy var session: URLSession = {
        let config = URLSessionConfiguration.background(withIdentifier: Self.sessionId)
        config.sessionSendsLaunchEvents = true
        config.isDiscretionary = false
        config.waitsForConnectivity = true
        return URLSession(configuration: config, delegate: self, delegateQueue: nil)
    }()

    /// - Parameters:
    ///   - root: the app's data folder (`MusicPlatformHost.dataDir()`).
    ///   - report: the host's answers to the core (progress, finished, failed).
    init(root: URL, report: @escaping @Sendable (SmartDownloadsIntent) -> Void) {
        self.root = root
        book = TransferBook { report(Self.intent($0)) }
        super.init()
        session.getAllTasks { [weak self] old in
            Self.note("ready, \(old.count) old tasks")
            guard let self else { return }
            old.forEach(self.takeOver)
            self.start()
        }
    }

    private func takeOver(_ task: URLSessionTask) {
        guard task.state == .running || task.state == .suspended else { return }
        guard let (transfer, path) = Self.parse(task), book.takeOver(transfer, path: path, stop: { task.cancel() }) else {
            task.cancel()
            return
        }
        // The app ended between making the task and starting it.
        if task.state == .suspended { task.resume() }
    }

    private static func intent(_ report: TransferBook.Report) -> SmartDownloadsIntent {
        switch report {
        case .progress(let transfer, let done, let total): .transferProgress(transfer: transfer, done: done, total: total)
        case .finished(let transfer, let size): .transferFinished(transfer: transfer, size: size)
        case .failed(let transfer, let permanent): .transferFailed(transfer: transfer, permanent: permanent)
        case .alive(let transfers): .transfersAlive(transfers: transfers.map { LiveTransfer(transfer: $0.transfer, path: $0.path) })
        case .listed(let files): .folderListed(files: files.map { DiskFile(name: $0.name, size: $0.size) })
        }
    }

    /// Nobody is signed in any more: every question and transfer ends, and nothing lands.
    func close() {
        lock.withLock { backlog = [] }
        book.close()
    }

    /// iOS woke the app for its transfers; returns when it may sleep again.
    func settled(until end: ContinuousClock.Instant) async {
        awake.renew()
        await rest.settled(until: end)
    }

    /// The app leaves the screen: the ways still being asked for keep it awake.
    func leaves() { awake.renew() }

    func urlSessionDidFinishEvents(forBackgroundURLSession session: URLSession) {
        Self.note("all events delivered")
        rest.allDelivered()
    }

    /// The steps of a transfer in a debug build's output (never an address: it carries the sign-in).
    private static func note(_ step: String) {
        #if DEBUG
        smartNote("host \(step)")
        #endif
    }

    /// Runs the commands that came before the old tasks were cleared.
    private func start() {
        lock.lock()
        ready = true
        let waiting = backlog
        backlog = []
        lock.unlock()
        rest.isReady()
        waiting.forEach(run)
    }

    /// Runs one command of the core (`wakeAt` is the model's: it needs a timer).
    func run(_ command: DownloadCommand) {
        lock.lock()
        if !ready {
            backlog.append(command)
            lock.unlock()
            return
        }
        lock.unlock()
        rest.step()
        switch command {
        case .download(let transfer, let url, let path, let allowCellular),
             .downloadCover(let transfer, let url, let path, let allowCellular):
            load(transfer: transfer, url: url, path: path, allowCellular: allowCellular)
        case .cancel(let transfer):
            book.cancel(transfer)
        case .delete(let path):
            if let file = file(at: path) { try? FileManager.default.removeItem(at: file) }
        case .listFolder(let path):
            book.list { files(in: path) }
        case .wakeAt:
            break
        }
    }

    /// The regular files of a folder the core named, with their sizes (it sets its directory right by what is really there
    /// after a killed run). A missing folder is an empty one; `nil` for a folder that cannot be read, so the core never takes a
    /// failed listing for an empty folder.
    private func files(in path: String) -> [TransferBook.File]? {
        guard let folder = file(at: path) else { return nil }
        let manager = FileManager.default
        var isDirectory: ObjCBool = false
        guard manager.fileExists(atPath: folder.path, isDirectory: &isDirectory) else {
            Self.note("folder is not there yet")
            return []
        }
        guard isDirectory.boolValue, let names = try? manager.contentsOfDirectory(atPath: folder.path) else { return nil }
        let files: [TransferBook.File] = names.compactMap { name in
            let values = try? folder.appendingPathComponent(name).resourceValues(forKeys: [.isRegularFileKey, .fileSizeKey])
            guard values?.isRegularFile == true else { return nil }
            return TransferBook.File(name: name, size: UInt64(max(values?.fileSize ?? 0, 0)))
        }
        Self.note("folder has \(files.count) files")
        return files
    }

    private func load(transfer: UInt64, url: String, path: String, allowCellular: Bool) {
        guard let address = URL(string: url), file(at: path) != nil else {
            book.fail(transfer, permanent: true)
            return
        }
        var request = URLRequest(url: address)
        // The core no longer stops a song when the Wi-Fi goes: the request itself keeps to "only over Wi-Fi", the question for its
        // way too. The system then waits for the Wi-Fi.
        request.allowsCellularAccess = allowCellular
        for header in ownHeadersFor(url: url) {
            request.setValue(header.value, forHTTPHeaderField: header.name)
            AddressAccess.ownHeader(header.name, header.value)
        }
        book.open(transfer, path: path)
        guard DownloadWay.carriesAccess(request) else {
            start(request, transfer: transfer, path: path)
            return
        }
        // A background session follows a redirect without asking and takes everything along. So the way is asked for first,
        // and another server gets a request without the sign-in and the own headers. The app stays awake until the last
        // question is answered: only then the system has the transfer and loads it while the app sleeps.
        let asked = request
        rest.asks()
        awake.hold()
        let question = Task { [weak self, awake, rest, turns] in
            defer {
                rest.answered()
                awake.release()
            }
            let way = await DownloadWay.find(asked) { question in
                do {
                    return try await turns.run { try await DownloadWay.ask(question) }
                } catch {
                    throw DownloadLine.asWait(error)
                }
            }
            switch way {
            case .own: Self.note("way \(transfer) own")
            case .elsewhere: Self.note("way \(transfer) elsewhere")
            case .unclear(let status): Self.note("way \(transfer) status \(status)")
            case .failed(let error): Self.note("way \(transfer) failed \((error as NSError).domain) \((error as NSError).code)")
            }
            guard let self, !Task.isCancelled else { return }
            switch way {
            case .own:
                self.start(asked, transfer: transfer, path: path)
            case .elsewhere(let address):
                var plain = URLRequest(url: address)
                plain.allowsCellularAccess = allowCellular
                self.start(plain, transfer: transfer, path: path)
            case .unclear(let status):
                self.book.fail(transfer, permanent: DownloadStatus.isFinal(status))
            case .failed:
                self.book.fail(transfer, permanent: false)
            }
        }
        book.asks(transfer) { question.cancel() }
    }

    /// Starts the transfer, unless the core has cancelled it while its way was asked for.
    private func start(_ request: URLRequest, transfer: UInt64, path: String) {
        let task = session.downloadTask(with: request)
        task.taskDescription = "\(transfer)\t\(path)"
        if book.goesOn(transfer, stop: { task.cancel() }) {
            task.resume()
        } else {
            task.taskDescription = nil
            task.cancel()
        }
    }

    /// The file for a path the core named; nil for a path that would leave the data folder.
    private func file(at path: String) -> URL? {
        guard !path.isEmpty, !path.hasPrefix("/"), !path.split(separator: "/").contains("..") else { return nil }
        return root.appendingPathComponent(path)
    }

    private static func parse(_ task: URLSessionTask) -> (transfer: UInt64, path: String)? {
        guard let text = task.taskDescription, let cut = text.firstIndex(of: "\t"),
              let transfer = UInt64(text[..<cut]) else { return nil }
        return (transfer, String(text[text.index(after: cut)...]))
    }

    // MARK: URLSessionDownloadDelegate

    func urlSession(_ session: URLSession, downloadTask: URLSessionDownloadTask, didWriteData written: Int64,
                    totalBytesWritten: Int64, totalBytesExpectedToWrite: Int64) {
        guard let (transfer, _) = Self.parse(downloadTask) else { return }
        book.progress(transfer, done: UInt64(max(totalBytesWritten, 0)),
                      total: totalBytesExpectedToWrite > 0 ? UInt64(totalBytesExpectedToWrite) : nil)
    }

    func urlSession(_ session: URLSession, downloadTask: URLSessionDownloadTask, didFinishDownloadingTo location: URL) {
        guard let (transfer, path) = Self.parse(downloadTask) else { return }
        rest.step()
        if let status = (downloadTask.response as? HTTPURLResponse)?.statusCode, !(200..<300).contains(status) {
            book.fail(transfer, permanent: DownloadStatus.isFinal(status))
            return
        }
        guard let target = file(at: path) else {
            book.fail(transfer, permanent: true)
            return
        }
        book.land(transfer, path: path) { Self.move(location, to: target) }
    }

    /// Puts a loaded file to its place and gives its size.
    private static func move(_ location: URL, to place: URL) -> UInt64? {
        var target = place
        let manager = FileManager.default
        do {
            try manager.createDirectory(at: target.deletingLastPathComponent(), withIntermediateDirectories: true)
            try? manager.removeItem(at: target)
            try manager.moveItem(at: location, to: target)
        } catch {
            return nil
        }
        // Music kept for offline listening is not a backup: it comes back from the server.
        var values = URLResourceValues()
        values.isExcludedFromBackup = true
        try? target.setResourceValues(values)
        return (try? manager.attributesOfItem(atPath: target.path)[.size] as? UInt64) ?? 0
    }

    func urlSession(_ session: URLSession, task: URLSessionTask, didCompleteWithError error: Error?) {
        guard let (transfer, _) = Self.parse(task), let error else { return }
        Self.note("task \(transfer) error \((error as NSError).domain) \((error as NSError).code)")
        rest.step()
        // A cancel of the core is already known to the book; one by the system (the app was swiped away) is a failure.
        book.fail(transfer, permanent: false)
    }
}

#if DEBUG
/// One step of the downloads in a debug build's output, and in the file a UI test names (`-MusicSmartLog <path>`).
/// Never an address: it carries the sign-in.
func smartNote(_ step: String) {
    fputs("[music-smart] \(step)\n", stderr)
    guard let path = UserDefaults.standard.string(forKey: "MusicSmartLog"), let file = FileHandle(forWritingAtPath: path) else { return }
    defer { try? file.close() }
    _ = try? file.seekToEnd()
    try? file.write(contentsOf: Data((step + "\n").utf8))
}
#endif
