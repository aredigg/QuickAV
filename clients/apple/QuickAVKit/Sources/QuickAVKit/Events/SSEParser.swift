import Foundation

/// One raw Server-Sent Event.
public struct SSEMessage: Sendable, Equatable {
    /// The event ID, when sent.
    public var id: String?
    /// The event name (`message` when none was sent).
    public var event: String
    /// The data lines joined with newlines.
    public var data: String
}

/// Parses the `text/event-stream` format line by line (WHATWG HTML §9.2.6).
///
/// Feed lines (without line endings) with ``feed(line:)``; a completed event is returned
/// at each blank line. Comment lines (`: ping`) are ignored.
public struct SSEParser: Sendable {
    /// The ID of the event being assembled.
    private var id: String?
    /// The name of the event being assembled.
    private var event: String?
    /// The data lines of the event being assembled.
    private var data: [String] = []

    /// Creates a parser.
    public init() {}

    /// Processes one line; returns an event when the line completes one.
    public mutating func feed(line: String) -> SSEMessage? {
        if line.isEmpty {
            defer { id = nil; event = nil; data = [] }
            guard !data.isEmpty || event != nil else { return nil }
            return SSEMessage(id: id, event: event ?? "message", data: data.joined(separator: "\n"))
        }
        if line.hasPrefix(":") { return nil }
        let (field, value): (Substring, Substring)
        if let colon = line.firstIndex(of: ":") {
            field = line[..<colon]
            var rest = line[line.index(after: colon)...]
            if rest.hasPrefix(" ") { rest = rest.dropFirst() }
            value = rest
        } else {
            (field, value) = (Substring(line), "")
        }
        switch field {
        case "id": id = String(value)
        case "event": event = String(value)
        case "data": data.append(String(value))
        default: break
        }
        return nil
    }
}
