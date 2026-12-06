import Foundation

/// What can go wrong talking to a server.
public enum APIError: Error, Sendable, Equatable {
    /// The server forgot this client's session (restart or long idle time); register again.
    case unknownSession
    /// The PIN was wrong.
    case wrongPIN
    /// Too many wrong PINs; wait a minute.
    case tooManyAttempts
    /// The server has no PIN.
    case noPIN
    /// The thing asked for does not exist (or is locked).
    case notFound
    /// The server refused the request with a stable error code.
    case server(status: Int, code: String, message: String)
    /// The server answered something this client cannot read.
    case invalidResponse(String)
    /// The network failed.
    case transport(String)

    /// Maps an HTTP status and error body to an error.
    static func from(status: Int, body: APIErrorBody?) -> Self {
        switch body?.error {
        case "unknown_session": .unknownSession
        case "wrong_pin": .wrongPIN
        case "too_many_attempts": .tooManyAttempts
        case "no_pin": .noPIN
        case "not_found": .notFound
        case let code?: .server(status: status, code: code, message: body?.message ?? "")
        case nil: status == 404 ? .notFound : .server(status: status, code: "http_\(status)", message: "")
        }
    }
}

extension APIError: LocalizedError {
    /// A sentence for people.
    public var errorDescription: String? {
        switch self {
        case .unknownSession: "The server restarted; reconnecting."
        case .wrongPIN: "Wrong PIN."
        case .tooManyAttempts: "Too many wrong PINs. Try again in a minute."
        case .noPIN: "This server has no PIN."
        case .notFound: "Not found."
        case .server(_, _, let message): message.isEmpty ? "The server refused the request." : message
        case .invalidResponse(let detail): "Unexpected answer from the server (\(detail))."
        case .transport(let detail): "Cannot reach the server (\(detail))."
        }
    }
}
