import Foundation

/// A change announced by the server.
public enum ServerEvent: Sendable, Equatable {
    /// Connected; the library is at this update ID.
    case hello(updateId: Int)
    /// A library change (`added`, `updated`, `moved`, `removed`, `purged`) for an item.
    case item(sequence: Int, item: Int, kind: String)
    /// The server could not replay all missed changes; reload everything.
    case reset(updateId: Int)
    /// The library's codec set changed; re-register capabilities.
    case codecs
    /// Profiles were created, renamed or deleted.
    case profiles
    /// A profile's state for an item changed; without an item, for several at once
    /// (marking a show watched).
    case state(profile: Int, item: Int?)
}

extension ServerEvent {
    /// The `data` shapes of the events.
    private struct Payload: Decodable {
        /// `hello`/`reset`.
        let updateId: Int?
        /// `item`.
        let seq: Int?
        /// `item`/`state`.
        let item: Int?
        /// `item`.
        let kind: String?
        /// `state`.
        let profile: Int?
    }

    /// Interprets a raw message; unknown events give `nil`.
    public init?(_ message: SSEMessage) {
        let payload = try? JSONDecoder().decode(Payload.self, from: Data(message.data.utf8))
        switch message.event {
        case "hello": self = .hello(updateId: payload?.updateId ?? 0)
        case "reset": self = .reset(updateId: payload?.updateId ?? 0)
        case "codecs": self = .codecs
        case "profiles": self = .profiles
        case "item":
            guard let payload, let seq = payload.seq, let item = payload.item, let kind = payload.kind else { return nil }
            self = .item(sequence: seq, item: item, kind: kind)
        case "state":
            guard let payload, let profile = payload.profile else { return nil }
            self = .state(profile: profile, item: payload.item)
        default: return nil
        }
    }
}

/// Follows a server's change feed (`GET /api/v1/events`) as an `AsyncSequence`.
///
/// Reconnects after failures with growing delays (1 s up to 30 s) and resumes with
/// `Last-Event-ID`, so no `item` event is missed while the connection was down (device
/// asleep, server restarting). The position starts at the first `hello` update ID, so
/// changes are caught up even when none had been seen before the drop. The sequence ends
/// only when the consuming task is cancelled.
public struct EventStream: AsyncSequence, Sendable {
    /// The element type.
    public typealias Element = ServerEvent

    /// The server base URL.
    private let baseURL: URL
    /// The URL session.
    private let urlSession: URLSession
    /// The sequence number to resume after, when known.
    private let resumeAfter: Int?

    /// Creates a stream for a server.
    public init(baseURL: URL, resumeAfter: Int? = nil, urlSession: URLSession = .shared) {
        self.baseURL = baseURL
        self.resumeAfter = resumeAfter
        self.urlSession = urlSession
    }

    /// Creates the iterator.
    public func makeAsyncIterator() -> AsyncStream<ServerEvent>.Iterator {
        let baseURL = baseURL
        let urlSession = urlSession
        let resumeAfter = resumeAfter
        let stream = AsyncStream<ServerEvent>(bufferingPolicy: .bufferingNewest(256)) { continuation in
            let task = Task {
                var lastID = resumeAfter
                var delay: Duration = .seconds(1)
                while !Task.isCancelled {
                    var request = URLRequest(url: Endpoint("events").url(base: baseURL))
                    request.setValue("text/event-stream", forHTTPHeaderField: "Accept")
                    request.timeoutInterval = 120
                    if let lastID {
                        request.setValue(String(lastID), forHTTPHeaderField: "Last-Event-ID")
                    }
                    do {
                        let (bytes, response) = try await urlSession.bytes(for: request)
                        guard (response as? HTTPURLResponse)?.statusCode == 200 else { throw URLError(.badServerResponse) }
                        delay = .seconds(1)
                        var parser = SSEParser()
                        for try await line in bytes.lines(keepingEmpty: true) {
                            guard let message = parser.feed(line: line), let event = ServerEvent(message) else { continue }
                            switch event {
                            case .item(let sequence, _, _): lastID = sequence
                            case .hello(let updateId) where lastID == nil: lastID = updateId
                            case .reset(let updateId): lastID = updateId
                            default: break
                            }
                            continuation.yield(event)
                        }
                    } catch {
                        if Task.isCancelled { break }
                    }
                    try? await Task.sleep(for: delay)
                    delay = Swift.min(delay * 2, .seconds(30))
                }
                continuation.finish()
            }
            continuation.onTermination = { _ in task.cancel() }
        }
        return stream.makeAsyncIterator()
    }
}

extension URLSession.AsyncBytes {
    /// Lines of the stream including empty lines (`AsyncLineSequence` drops them, but SSE
    /// needs them to delimit events). Handles `\n`, `\r\n` and `\r` endings.
    func lines(keepingEmpty: Bool) -> AsyncThrowingStream<String, any Error> {
        AsyncThrowingStream { continuation in
            let task = Task {
                var buffer: [UInt8] = []
                var lastWasCR = false
                do {
                    for try await byte in self {
                        switch byte {
                        case UInt8(ascii: "\n"):
                            if lastWasCR { lastWasCR = false; continue }
                            continuation.yield(String(decoding: buffer, as: UTF8.self))
                            buffer.removeAll(keepingCapacity: true)
                        case UInt8(ascii: "\r"):
                            lastWasCR = true
                            continuation.yield(String(decoding: buffer, as: UTF8.self))
                            buffer.removeAll(keepingCapacity: true)
                        default:
                            lastWasCR = false
                            buffer.append(byte)
                        }
                    }
                    continuation.finish()
                } catch {
                    continuation.finish(throwing: error)
                }
            }
            continuation.onTermination = { _ in task.cancel() }
        }
    }
}
