import Foundation

extension API {
    func eventStream(_ path: String, onRefresh: @Sendable () async -> Void) async throws {
        guard let token else { throw URLError(.userAuthenticationRequired) }
        var request = URLRequest(url: base.appendingPathComponent(String(path.dropFirst())))
        request.setValue("Bearer " + token, forHTTPHeaderField: "Authorization")
        request.setValue("text/event-stream", forHTTPHeaderField: "Accept")
        request.cachePolicy = .reloadIgnoringLocalCacheData
        // The service sends a refresh heartbeat every 30 seconds.
        request.timeoutInterval = 40
        let (bytes, response) = try await session.bytes(for: request)
        let task = bytes.task
        defer { task.cancel() }
        guard let http = response as? HTTPURLResponse else { throw URLError(.badServerResponse) }
        if http.statusCode == 401 { throw ServiceError(status: 401, message: "Please sign in again.") }
        guard http.statusCode == 200, http.mimeType == "text/event-stream" else {
            throw URLError(.badServerResponse)
        }
        try await withTaskCancellationHandler {
            var event = RefreshEvent()
            for try await byte in bytes {
                try Task.checkCancellation()
                if try event.consume(byte) { await onRefresh() }
            }
        } onCancel: {
            task.cancel()
        }
    }
}

// Keep event boundaries across network chunks. Ignore comments and other payloads.
struct RefreshEvent {
    private var line: [UInt8] = []
    private var afterCR = false
    private var firstLine = true
    private var matches: Bool?

    mutating func consume(_ byte: UInt8) throws -> Bool {
        let skipLF = afterCR && byte == 10
        afterCR = byte == 13
        if skipLF { return false }
        if byte != 10 && byte != 13 {
            guard line.count < 4096 else { throw URLError(.cannotParseResponse) }
            line.append(byte)
            return false
        }
        if firstLine {
            firstLine = false
            if line.starts(with: [0xef, 0xbb, 0xbf]) { line.removeFirst(3) }
        }
        defer { line.removeAll(keepingCapacity: true) }
        if line.isEmpty {
            defer { matches = nil }
            return matches == true
        }
        let field = String(decoding: line, as: UTF8.self)
        if field == "data" || field.hasPrefix("data:") {
            matches = matches == nil && (field == "data: refresh" || field == "data:refresh")
        }
        return false
    }
}
