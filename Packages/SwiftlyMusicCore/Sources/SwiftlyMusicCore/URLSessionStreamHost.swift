import Foundation

/// The Apple host of the core's streamed HTTP (`StreamHttp`): one `URLSession` data task per request,
/// and the body goes to the core in the pieces it arrives in, so a server transcode (no length, no end)
/// plays from its first bytes instead of after its whole download.
///
/// `open` returns at once with an id; the delegate (one serial queue, so the pieces stay in order) calls
/// the sink: `head`, `chunk` for every piece, then `finish` or `fail`. `cancel(id:)` cancels the task and
/// the sink hears nothing more for it. The core leads the way at a redirect itself: a request with `noRedirects`
/// (all of its own) ends with the 3xx answer.
///
/// Not compiled on the machine that wrote it (Linux): the chat compiles it on the Mac.
public final class URLSessionStreamHost: NSObject, StreamHttp, URLSessionDataDelegate, @unchecked Sendable {
    private let lock = NSLock()
    private var nextId: UInt64 = 0
    private var tasks: [UInt64: URLSessionDataTask] = [:]
    private var sinks: [Int: StreamSink] = [:]
    /// Tasks whose redirect is the answer.
    private var staying: Set<Int> = []
    private var session: URLSession!

    public override init() {
        super.init()
        let configuration = URLSessionConfiguration.default
        configuration.waitsForConnectivity = false
        // 15 s of silence ends a stream; the song itself may take as long as it needs.
        configuration.timeoutIntervalForRequest = 15
        configuration.timeoutIntervalForResource = 30 * 60
        configuration.urlCache = nil
        configuration.requestCachePolicy = .reloadIgnoringLocalCacheData
        let queue = OperationQueue()
        queue.name = "swiftly.music.stream-host"
        queue.maxConcurrentOperationCount = 1
        session = URLSession(configuration: configuration, delegate: self, delegateQueue: queue)
    }

    public func open(request: NetRequest, sink: StreamSink) -> UInt64 {
        guard let url = URL(string: request.url) else {
            sink.fail(code: Int32(NSURLErrorBadURL), text: "bad address")
            return 0
        }
        var urlRequest = URLRequest(url: url)
        urlRequest.httpMethod =
            switch request.method {
            case .get: "GET"
            case .post: "POST"
            case .put: "PUT"
            case .delete: "DELETE"
            case .patch: "PATCH"
            }
        for header in request.headers { urlRequest.setValue(header.value, forHTTPHeaderField: header.name) }
        urlRequest.httpBody = request.body
        // The way led over another server: no cookies go along, and none are kept.
        if request.noOwnHeaders { urlRequest.httpShouldHandleCookies = false }
        if let ms = request.timeoutMs { urlRequest.timeoutInterval = Double(ms) / 1000 }
        let task = session.dataTask(with: urlRequest)
        lock.lock()
        nextId += 1
        let id = nextId
        tasks[id] = task
        sinks[task.taskIdentifier] = sink
        if request.noRedirects { staying.insert(task.taskIdentifier) }
        lock.unlock()
        task.resume()
        return id
    }

    public func cancel(id: UInt64) {
        lock.lock()
        let task = tasks.removeValue(forKey: id)
        if let task { sinks.removeValue(forKey: task.taskIdentifier) }
        lock.unlock()
        task?.cancel()
    }

    private func sink(for task: URLSessionTask) -> StreamSink? {
        lock.lock()
        defer { lock.unlock() }
        return sinks[task.taskIdentifier]
    }

    private func forget(_ task: URLSessionTask) -> StreamSink? {
        lock.lock()
        defer { lock.unlock() }
        tasks = tasks.filter { $0.value.taskIdentifier != task.taskIdentifier }
        staying.remove(task.taskIdentifier)
        return sinks.removeValue(forKey: task.taskIdentifier)
    }

    public func urlSession(
        _ session: URLSession, task: URLSessionTask, willPerformHTTPRedirection response: HTTPURLResponse,
        newRequest request: URLRequest, completionHandler: @escaping @Sendable (URLRequest?) -> Void
    ) {
        lock.lock()
        let stays = staying.contains(task.taskIdentifier)
        lock.unlock()
        completionHandler(stays ? nil : request)
    }

    public func urlSession(
        _ session: URLSession, dataTask: URLSessionDataTask, didReceive response: URLResponse,
        completionHandler: @escaping @Sendable (URLSession.ResponseDisposition) -> Void
    ) {
        if let http = response as? HTTPURLResponse, let sink = sink(for: dataTask) {
            var headers: [NetHeader] = []
            for (name, value) in http.allHeaderFields {
                if let name = name as? String, let value = value as? String {
                    headers.append(NetHeader(name: name, value: value))
                }
            }
            sink.head(
                status: UInt16(clamping: http.statusCode), headers: headers, url: http.url?.absoluteString)
        }
        completionHandler(.allow)
    }

    public func urlSession(_ session: URLSession, dataTask: URLSessionDataTask, didReceive data: Data) {
        sink(for: dataTask)?.chunk(data: data)
    }

    public func urlSession(_ session: URLSession, task: URLSessionTask, didCompleteWithError error: Error?) {
        guard let sink = forget(task) else { return }
        if let error {
            let ns = error as NSError
            sink.fail(code: Int32(clamping: ns.code), text: ns.localizedDescription)
        } else {
            sink.finish()
        }
    }
}
