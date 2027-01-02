import Foundation
import Network

/// A small web site on this machine, over plain HTTP. It hangs up on a
/// secure handshake at once, as a site without HTTPS does.
final class LocalSite: @unchecked Sendable {
    struct Answer {
        var status = "200 OK"
        var headers: [String: String] = [:]
        var body = ""
        /// Never answered: the load hangs.
        var hangs = false

        static func html(_ body: String) -> Answer {
            Answer(headers: ["Content-Type": "text/html"], body: body)
        }
    }

    private let listener: NWListener
    private let queue = DispatchQueue(label: "local-site")
    private let lock = NSLock()
    private var pages: [String: Answer]
    private var seen: [String] = []
    private var open: [NWConnection] = []

    /// Paths asked for so far.
    var requests: [String] { lock.withLock { seen } }
    var address: String { "http://127.0.0.1:\(listener.port?.rawValue ?? 0)" }

    init(_ pages: [String: Answer]) async throws {
        self.pages = pages
        let parameters = NWParameters.tcp
        parameters.requiredLocalEndpoint = .hostPort(host: "127.0.0.1", port: .any)
        listener = try NWListener(using: parameters)
        listener.newConnectionHandler = { [weak self] in self?.serve($0) }
        await withCheckedContinuation { (ready: CheckedContinuation<Void, Never>) in
            listener.stateUpdateHandler = { [listener] state in
                if case .ready = state {
                    listener.stateUpdateHandler = nil
                    ready.resume()
                }
            }
            listener.start(queue: queue)
        }
    }

    func set(_ path: String, _ answer: Answer) { lock.withLock { pages[path] = answer } }

    func stop() {
        listener.cancel()
        lock.withLock { open }.forEach { $0.cancel() }
    }

    private func serve(_ connection: NWConnection) {
        lock.withLock { open.append(connection) }
        connection.start(queue: queue)
        connection.receive(minimumIncompleteLength: 1, maximumLength: 65_536) { [weak self] data, _, _, _ in
            guard let self, let data, data.first != 0x16 else { return connection.cancel() }
            let line = String(decoding: data, as: UTF8.self).split(separator: "\r\n").first ?? ""
            let path = String(line.split(separator: " ").dropFirst().first ?? "/")
            let answer = self.lock.withLock {
                self.seen.append(path)
                return self.pages[path] ?? Answer(status: "404 Not Found", body: "none")
            }
            guard !answer.hangs else { return }
            var head = "HTTP/1.1 \(answer.status)\r\nConnection: close\r\nCache-Control: no-store\r\n"
            head += "Content-Length: \(answer.body.utf8.count)\r\n"
            for (name, value) in answer.headers { head += "\(name): \(value)\r\n" }
            connection.send(
                content: Data((head + "\r\n" + answer.body).utf8),
                completion: .contentProcessed { _ in connection.cancel() }
            )
        }
    }
}
