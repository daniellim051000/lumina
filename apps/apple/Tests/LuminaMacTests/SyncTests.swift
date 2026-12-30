import Foundation
import LuminaCore
import XCTest

@testable import LuminaMac

private final class StreamProbe: @unchecked Sendable {
    private let lock = NSLock()
    private var streams: [Int: TestTransport] = [:]
    private var starts: [Int: Int] = [:]
    func opened(_ port: Int, _ stream: TestTransport) {
        lock.withLock {
            starts[port, default: 0] += 1
            streams[port] = stream
        }
    }
    func closed(_ port: Int, _ stream: TestTransport) {
        lock.withLock {
            if streams[port] === stream { streams[port] = nil }
        }
    }
    func count(_ port: Int) -> Int { lock.withLock { starts[port] ?? 0 } }
    func active(_ port: Int) -> TestTransport? { lock.withLock { streams[port] } }
}

private final class TestTransport: URLProtocol {
    static let probe = StreamProbe()
    func sendBurst() {
        for chunk in [
            ": heartbeat\n\ndata: ref", "resh\r\n\r\n", String(repeating: "data: refresh\n\n", count: 10),
        ] {
            client?.urlProtocol(self, didLoad: Data(chunk.utf8))
        }
    }
    func disconnect() {
        if let port = request.url?.port { Self.probe.closed(port, self) }
        client?.urlProtocolDidFinishLoading(self)
    }
    override class func canInit(with request: URLRequest) -> Bool { true }
    override class func canonicalRequest(for request: URLRequest) -> URLRequest { request }
    override func stopLoading() {
        if let port = request.url?.port { Self.probe.closed(port, self) }
    }
    override func startLoading() {
        guard let url = request.url else { return }
        let profile =
            #"{"email":"demo@lumina.test","name":"Avery","id":"fixture-sync","timezone":"Asia/Kuala_Lumpur","theme":"dark","notifications":false,"week_start":1,"version":2,"onboarded":true}"#
        let body: String
        let status: Int
        if url.port == 59164 {
            client?.urlProtocol(self, didFailWithError: URLError(.notConnectedToInternet))
            return
        }
        if url.path != "/api/v1/auth/device" {
            XCTAssertTrue(request.value(forHTTPHeaderField: "Authorization")?.hasPrefix("Bearer ") == true)
        }
        if url.path == "/api/v1/events", let port = url.port {
            XCTAssertEqual(request.httpMethod, "GET")
            XCTAssertEqual(request.value(forHTTPHeaderField: "Accept"), "text/event-stream")
            Self.probe.opened(port, self)
            let available = port != 59166
            let response = HTTPURLResponse(
                url: url, statusCode: available ? 200 : 503, httpVersion: nil,
                headerFields: ["Content-Type": "text/event-stream; charset=utf-8"])!
            client?.urlProtocol(self, didReceive: response, cacheStoragePolicy: .notAllowed)
            if available { sendBurst() } else { disconnect() }
            return
        }
        if url.path == "/api/v1/tasks/returned" {
            XCTAssertEqual(request.httpMethod, "PUT")
            var data = request.httpBody
            if let stream = request.httpBodyStream {
                stream.open()
                defer { stream.close() }
                var buffer = [UInt8](repeating: 0, count: 2048)
                let count = stream.read(&buffer, maxLength: buffer.count)
                if count > 0 { data = Data(buffer.prefix(count)) }
            }
            let input = data.flatMap { try? JSONDecoder().decode(TaskInput.self, from: $0) }
            XCTAssertEqual(input?.version, 3)
            XCTAssertEqual(input?.in_progress, true)
            XCTAssertEqual(input?.completed, false)
            XCTAssertEqual(input?.scheduled_on, "2026-12-29")
            XCTAssertEqual(input?.due_on, "2026-12-30")
            XCTAssertEqual(input?.reminder_at, "2026-12-28T00:00:00Z")
            let response = HTTPURLResponse(url: url, statusCode: 409, httpVersion: nil, headerFields: nil)!
            client?.urlProtocol(self, didReceive: response, cacheStoragePolicy: .notAllowed)
            client?.urlProtocol(self, didLoad: Data(#"{"code":"conflict","message":"Changed"}"#.utf8))
            client?.urlProtocolDidFinishLoading(self)
            return
        }
        if url.path == "/api/v1/me/email" {
            XCTAssertEqual(request.httpMethod, "POST")
            XCTAssertEqual(request.value(forHTTPHeaderField: "X-Lumina"), "1")
            var data = request.httpBody
            if let stream = request.httpBodyStream {
                stream.open()
                defer { stream.close() }
                var buffer = [UInt8](repeating: 0, count: 1024)
                let count = stream.read(&buffer, maxLength: buffer.count)
                if count > 0 { data = Data(buffer.prefix(count)) }
            }
            let body = data.flatMap { try? JSONDecoder().decode(Credentials.self, from: $0) }
            XCTAssertEqual(body?.email, "changed@lumina.test")
            XCTAssertTrue(body?.password.isEmpty == false)
            let response = HTTPURLResponse(url: url, statusCode: 401, httpVersion: nil, headerFields: nil)!
            client?.urlProtocol(self, didReceive: response, cacheStoragePolicy: .notAllowed)
            client?.urlProtocol(
                self, didLoad: Data(#"{"code":"unauthenticated","message":"Unauthorized"}"#.utf8))
            client?.urlProtocolDidFinishLoading(self)
            return
        }
        status = url.path == "/api/v1/me/delete" ? 409 : 200
        switch url.path {
        case "/api/v1/me/delete":
            body = #"{"code":"owner_transfer_required","message":"Transfer ownership first"}"#
        case "/api/v1/auth/device":
            XCTAssertEqual(request.value(forHTTPHeaderField: "X-Lumina"), "1")
            XCTAssertEqual(request.httpMethod, "POST")
            body = #"{"user":\#(profile),"bearer":"\#(UUID().uuidString)"}"#
        case "/api/v1/me": body = profile
        case "/api/v1/projects": body = #"{"items":[],"invites_left":4}"#
        case "/api/v1/insights": body = #"{"days":[]}"#
        case "/api/v1/focus":
            body =
                #"{"settings":{"presets":[{"name":"Classic","work_seconds":1500,"short_seconds":300,"long_seconds":900,"interval":4}],"selected":0,"version":1},"session":null,"cycle":0,"server_time":"2026-10-01T06:00:00Z"}"#
        case "/api/v1/tasks":
            if url.query == nil {
                body = #"{"items":[],"next_cursor":"page2"}"#
            } else {
                XCTAssertEqual(url.query, "cursor=page2")
                body =
                    #"{"items":[{"id":"returned","created_by":"fixture-sync","completed":false,"title":"Book tickets","notes":"travel","labels":["weekend"],"priority":1,"recurrence":"none","version":3}],"next_cursor":null}"#
            }
        case "/api/v1/journal/pages", "/api/v1/journal/templates", "/api/v1/focus/history":
            body = #"{"items":[]}"#
        default:
            XCTFail("Unexpected operation")
            return
        }
        let response = HTTPURLResponse(url: url, statusCode: status, httpVersion: nil, headerFields: nil)!
        client?.urlProtocol(self, didReceive: response, cacheStoragePolicy: .notAllowed)
        client?.urlProtocol(self, didLoad: Data(body.utf8))
        client?.urlProtocolDidFinishLoading(self)
    }
}
@MainActor final class SyncTests: XCTestCase {
    private func service(_ port: Int) -> API {
        let cfg = URLSessionConfiguration.ephemeral
        cfg.protocolClasses = [TestTransport.self]
        return API(
            base: URL(string: "http://localhost:\(port)/api/v1")!, token: UUID().uuidString,
            session: URLSession(configuration: cfg))
    }

    private func waitFor(_ seconds: Int = 3, condition: () -> Bool) async throws {
        let start = ContinuousClock.now
        while !condition() && start.duration(to: .now) < .seconds(seconds) {
            try await Task.sleep(for: .milliseconds(30))
        }
        XCTAssertTrue(condition())
    }

    func testStartupKeychainReadIsOffMainThreadAndDoesNotReplaceANewerSession() async throws {
        let s = Store()
        s.startSync { _ in
            XCTAssertFalse(Thread.isMainThread)
            Thread.sleep(forTimeInterval: 0.05)
            return "old-session"
        }
        s.stopSync()
        try await Task.sleep(for: .milliseconds(160))
        XCTAssertNil(s.api.token)
        s.startSync { _ in
            XCTAssertFalse(Thread.isMainThread)
            return nil
        }
        try await waitFor { !s.loading }
        XCTAssertNil(s.api.token)
        s.stopSync()
    }

    func testStalledKeychainReturnsToSignInAndIgnoresLateCredential() async throws {
        let s = Store()
        s.startSync(credentialTimeout: .milliseconds(20)) { _ in
            Thread.sleep(forTimeInterval: 0.2)
            return "stale"
        }
        defer { s.stopSync() }
        try await waitFor { !s.loading }
        XCTAssertFalse(s.notice.isEmpty)
        try await Task.sleep(for: .milliseconds(250))
        XCTAssertNil(s.api.token)
        XCTAssertNil(s.user)
    }

    func testEventsDebounceReconnectAndCancel() async throws {
        let s = Store()
        s.api = service(59165)
        let probe = TestTransport.probe
        let defaults = UserDefaults.standard
        let oldTheme = defaults.string(forKey: "appearance")
        let oldID = defaults.string(forKey: "signedInID")
        defer {
            s.stopSync()
            defaults.set(oldTheme, forKey: "appearance")
            defaults.set(oldID, forKey: "signedInID")
            defaults.removeObject(forKey: "drafts.fixture-sync")
        }
        s.startSync()
        s.startSync()
        try await waitFor { s.loaded && s.lastEvent != nil }
        XCTAssertEqual(probe.count(59165), 1)
        XCTAssertEqual(s.revision, 1)
        s.panel = .task(s.tasks.first)
        let draft = "Unsent task edits"
        s.saveDraft("task", draft)
        s.workspace.search = "travel"
        s.previewingTheme = true
        s.theme = "light"
        let first = try XCTUnwrap(probe.active(59165))
        first.sendBurst()
        try await waitFor { s.revision == 2 }
        XCTAssertEqual(s.draft("task", as: String.self), draft)
        XCTAssertEqual(s.panel?.id, "taskreturned")
        XCTAssertEqual(s.workspace.search, "travel")
        XCTAssertEqual(s.theme, "light")
        first.disconnect()
        try await waitFor { s.revision >= 3 }
        XCTAssertEqual(probe.count(59165), 2)
        XCTAssertEqual(s.revision, 3)
        s.api = service(59167)
        try await waitFor { probe.active(59165) == nil && s.revision >= 4 }
        XCTAssertNil(s.panel)
        XCTAssertEqual(s.workspace.search, "")
        XCTAssertEqual(s.workspace.layout, .list)
        XCTAssertEqual(probe.count(59167), 1)
        s.api.token = nil
        try await waitFor { probe.active(59167) == nil }
        XCTAssertNil(s.lastEvent)
        XCTAssertNil(s.user)
        XCTAssertTrue(s.tasks.isEmpty)
        try await Task.sleep(for: .milliseconds(1150))
        XCTAssertEqual(probe.count(59167), 1)
        XCTAssertEqual(s.revision, 4)
    }

    func testUnavailableEventsPollWithinEightSeconds() async throws {
        let s = Store()
        let defaults = UserDefaults.standard
        let oldTheme = defaults.string(forKey: "appearance")
        let oldID = defaults.string(forKey: "signedInID")
        defer {
            s.stopSync()
            defaults.set(oldTheme, forKey: "appearance")
            defaults.set(oldID, forKey: "signedInID")
        }
        s.api = service(59166)
        let start = ContinuousClock.now
        s.startSync()
        try await waitFor(8) { s.revision >= 2 }
        XCTAssertGreaterThanOrEqual(start.duration(to: .now), .seconds(6))
        XCTAssertGreaterThan(TestTransport.probe.count(59166), 1)
        XCTAssertNil(s.lastEvent)
    }

    func testChangeEmailSendsCredentialsAndRetainsValidDeviceOnWrongPassword() async throws {
        let s = Store()
        s.api = service(59169)
        s.user = try await s.api.profile()
        s.panel = .account
        s.perform {
            _ = try await s.api.changeEmail(.init(email: "changed@lumina.test", password: UUID().uuidString))
        }
        try await waitFor { !s.busy }
        XCTAssertTrue(s.error.contains("current password"))
        XCTAssertEqual(s.panel?.id, "account")
        XCTAssertNotNil(s.api.token)
    }

    func testAccountConflictKeepsDraftAndAccountOpen() async throws {
        let s = Store()
        s.api = service(59168)
        let profile = try await s.api.profile()
        s.user = profile
        s.panel = .account
        let draft = EntryInput(body: "A local draft", tags: ["private"])
        defer { UserDefaults.standard.removeObject(forKey: "drafts." + profile.id) }
        s.saveDraft("journal.new", draft)
        s.perform {
            _ = try await s.api.closeAccount(.init(password: UUID().uuidString))
            s.clear()
        }
        try await waitFor { !s.busy }
        XCTAssertTrue(s.error.contains("Manage project"))
        XCTAssertEqual(s.panel?.id, "account")
        XCTAssertEqual(s.user?.id, profile.id)
        XCTAssertEqual(s.draft("journal.new", as: EntryInput.self), draft)
    }

    func testScheduleConflictRefreshAndOfflineMove() async throws {
        let s = Store()
        let defaults = UserDefaults.standard
        let theme = defaults.string(forKey: "appearance")
        let id = defaults.string(forKey: "signedInID")
        defer {
            defaults.set(theme, forKey: "appearance")
            defaults.set(id, forKey: "signedInID")
        }
        s.api = service(59170)
        await s.refresh()
        s.tasks[0].due_on = "2026-12-30"
        s.tasks[0].reminder_at = "2026-12-28T00:00:00Z"
        s.tasks[0].in_progress = true
        s.schedule(s.tasks[0], on: "2026-12-29")
        try await waitFor { !s.busy }
        XCTAssertEqual(s.revision, 2)
        XCTAssertFalse(s.error.isEmpty)
        XCTAssertNil(s.tasks.first?.scheduled_on)
        let latest = try XCTUnwrap(s.tasks.first)
        s.api = service(59164)
        s.move(latest, to: .done)
        try await waitFor { !s.busy }
        XCTAssertFalse(s.error.isEmpty)
        XCTAssertEqual(s.tasks, [latest])
    }

    func testDeviceProfilePaginationAndOfflineRetention() async throws {
        let cfg = URLSessionConfiguration.ephemeral
        cfg.protocolClasses = [TestTransport.self]
        let session = URLSession(configuration: cfg)
        let store = Store()
        let defaults = UserDefaults.standard
        let oldTheme = defaults.string(forKey: "appearance")
        let oldID = defaults.string(forKey: "signedInID")
        defer {
            defaults.set(oldTheme, forKey: "appearance")
            defaults.set(oldID, forKey: "signedInID")
        }
        store.api = API(base: URL(string: "http://localhost:59163/api/v1")!, session: session)
        let result = try await store.api.deviceLogin(
            .init(email: "demo@lumina.test", password: UUID().uuidString))
        store.api.token = result.bearer
        await store.refresh()
        XCTAssertTrue(store.loaded)
        XCTAssertEqual(store.theme, "dark")
        XCTAssertEqual(store.tasks.count, 1)
        XCTAssertEqual(store.invitesLeft, 4)
        XCTAssertEqual(store.preset?.work_seconds, 1500)
        store.workspace.scope = .personal
        store.workspace.search = "WEEKEND"
        XCTAssertEqual(store.visible.first?.title, "Book tickets")
        store.previewingTheme = true
        store.theme = "light"
        await store.refresh()
        XCTAssertEqual(store.theme, "light")
        store.api = API(
            base: URL(string: "http://localhost:59164/api/v1")!, token: result.bearer, session: session)
        await store.refresh()
        XCTAssertFalse(store.syncError.isEmpty)
        XCTAssertEqual(store.tasks.first?.version, 3)
    }
}
