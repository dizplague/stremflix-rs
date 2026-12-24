import Foundation
import StremflixEngine

struct EngineError: LocalizedError {
    let message: String
    var errorDescription: String? { message }
}

/// The Rust engine; `Request` in ios/engine/src/lib.rs lists its methods. Lives as long as the app.
final class Engine: @unchecked Sendable {
    private let handle: OpaquePointer

    init(directory: URL) throws {
        var error: UnsafeMutablePointer<CChar>?
        guard let handle = sf_engine_open(directory.path, true, &error) else {
            defer { sf_string_free(error) }
            throw EngineError(message: error.map { String(cString: $0) } ?? "The engine didn't start.")
        }
        self.handle = handle
    }

    func call<T: Decodable>(_ method: String, _ params: [String: Any] = [:]) async throws -> T {
        let answer = try JSONDecoder().decode(Answer<T>.self, from: await send(method, params))
        guard let ok = answer.ok else { throw EngineError(message: answer.error ?? "Empty answer.") }
        return ok
    }

    /// For methods that answer with nothing.
    func run(_ method: String, _ params: [String: Any] = [:]) async throws {
        let answer = try JSONDecoder().decode(Failure.self, from: await send(method, params))
        if let error = answer.error { throw EngineError(message: error) }
    }

    private func send(_ method: String, _ params: [String: Any]) async throws -> Data {
        let json = String(decoding: try JSONSerialization.data(withJSONObject: params), as: UTF8.self)
        return await withCheckedContinuation { continuation in
            let context = Unmanaged.passRetained(Pending(continuation)).toOpaque()
            sf_call(handle, method, json, context) { context, json in
                let pending = Unmanaged<Pending>.fromOpaque(context!).takeRetainedValue()
                pending.continuation.resume(returning: Data(String(cString: json!).utf8))
            }
        }
    }

    private struct Answer<T: Decodable>: Decodable { let ok: T?; let error: String? }
    private struct Failure: Decodable { let error: String? }
    private final class Pending {
        let continuation: CheckedContinuation<Data, Never>
        init(_ c: CheckedContinuation<Data, Never>) { continuation = c }
    }
}
