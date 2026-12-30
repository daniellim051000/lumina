import Foundation
import LocalAuthentication
import Security

public struct ServiceError: LocalizedError {
    public let status: Int
    public let message: String
    public var code: String? = nil
    public var errorDescription: String? { message }
}

public struct API: Sendable {
    public var token: String?
    public let base: URL
    public let session: URLSession
    public init(
        base: URL = URL(string: "http://localhost:5150/api/v1")!, token: String? = nil, session: URLSession? = nil
    ) {
        self.base = base
        self.token = token
        let config = URLSessionConfiguration.ephemeral
        config.httpShouldSetCookies = false
        config.httpCookieStorage = nil
        config.timeoutIntervalForRequest = 8
        self.session = session ?? URLSession(configuration: config)
    }

    func request(
        _ method: String, _ path: String, query: [String: String?] = [:], data: Data? = nil,
        mime: String = "application/json"
    ) async throws -> Data {
        var components = URLComponents(
            url: base.appendingPathComponent(String(path.dropFirst())), resolvingAgainstBaseURL: false)!
        let items = query.compactMap { k, v in v.map { URLQueryItem(name: k, value: $0) } }
        components.queryItems = items.isEmpty ? nil : items
        var req = URLRequest(url: components.url!)
        req.httpMethod = method
        req.httpBody = data
        if let token { req.setValue("Bearer " + token, forHTTPHeaderField: "Authorization") }
        if method != "GET" { req.setValue("1", forHTTPHeaderField: "X-Lumina") }
        if data != nil { req.setValue(mime, forHTTPHeaderField: "Content-Type") }
        let (payload, response) = try await session.data(for: req)
        let status = (response as? HTTPURLResponse)?.statusCode ?? 0
        guard (200..<300).contains(status) else {
            let detail = try? JSONDecoder().decode(Problem.self, from: payload)
            let message: String
            switch (status, detail?.code) {
            case (409, "owner_transfer_required"):
                message =
                    "Before deleting your account, open each shared project you own. Choose Manage project, then Manage beside another member and Transfer ownership. Return here to retry."
            case (409, _):
                message =
                    "This record changed elsewhere. Your draft is retained. Reload the latest version to continue."
            default:
                message = detail?.message ?? "The server returned HTTP \(status)."
            }
            throw ServiceError(status: status, message: message, code: detail?.code)
        }
        return payload
    }
}

public struct Credential {
    private let key: [String: Any]
    public init(base: URL) {
        key = [
            kSecClass as String: kSecClassGenericPassword, kSecAttrService as String: "app.lumina.mac.device",
            kSecAttrAccount as String: base.absoluteString,
        ]
    }
    public func read() -> String? {
        var q = key
        // Automatic restoration must not prompt before the window is visible.
        // If user interaction is needed, use the regular sign-in screen.
        let context = LAContext()
        context.interactionNotAllowed = true
        q[kSecUseAuthenticationContext as String] = context
        q[kSecReturnData as String] = true
        var value: CFTypeRef?
        guard SecItemCopyMatching(q as CFDictionary, &value) == errSecSuccess, let data = value as? Data else {
            return nil
        }
        return String(data: data, encoding: .utf8)
    }
    public func save(_ token: String) throws {
        let attrs =
            [
                kSecValueData as String: Data(token.utf8),
                kSecAttrAccessible as String: kSecAttrAccessibleWhenUnlockedThisDeviceOnly,
            ] as [String: Any]
        var result = SecItemUpdate(key as CFDictionary, attrs as CFDictionary)
        if result == errSecItemNotFound {
            result = SecItemAdd(key.merging(attrs) { _, new in new } as CFDictionary, nil)
        }
        guard result == errSecSuccess else {
            throw ServiceError(status: 0, message: "Keychain could not save your device session.")
        }
    }
    public func clear() { SecItemDelete(key as CFDictionary) }
}

public func instant(_ s: String?) -> Date? {
    guard let s else { return nil }
    let f = ISO8601DateFormatter()
    f.formatOptions = [.withInternetDateTime, .withFractionalSeconds]
    return f.date(from: s) ?? ISO8601DateFormatter().date(from: s)
}

extension PlannerTask {
    public var input: TaskInput {
        TaskInput(
            assignee_id: assignee_id, completed: completed, due_on: due_on,
            in_progress: !completed && in_progress == true, labels: labels, notes: notes,
            parent_id: parent_id, priority: priority, project_id: project_id, recurrence: recurrence,
            reminder_at: reminder_at, scheduled_on: scheduled_on, title: title, version: version)
    }
}
