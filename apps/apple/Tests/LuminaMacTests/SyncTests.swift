import Foundation
import LuminaCore
import XCTest

@testable import LuminaMac

private final class TestTransport: URLProtocol {
    override class func canInit(with request: URLRequest) -> Bool { true }
    override class func canonicalRequest(for request: URLRequest) -> URLRequest { request }
    override func stopLoading() {}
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
        status = 200
        switch url.path {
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
        case "/api/v1/journal", "/api/v1/focus/history": body = #"{"items":[]}"#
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
        let result = try await store.api.deviceLogin(.init(email: "demo@lumina.test", password: UUID().uuidString))
        store.api.token = result.bearer
        await store.refresh()
        XCTAssertTrue(store.loaded)
        XCTAssertEqual(store.theme, "dark")
        XCTAssertEqual(store.tasks.count, 1)
        XCTAssertEqual(store.invitesLeft, 4)
        XCTAssertEqual(store.preset?.work_seconds, 1500)
        store.navigate("Inbox")
        store.search = "WEEKEND"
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
