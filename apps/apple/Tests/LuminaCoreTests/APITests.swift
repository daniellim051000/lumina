import Foundation
import XCTest

@testable import LuminaCore

private final class Stub: URLProtocol {
    override class func canInit(with request: URLRequest) -> Bool { true }
    override class func canonicalRequest(for request: URLRequest) -> URLRequest { request }
    override func startLoading() {
        XCTAssertEqual(request.value(forHTTPHeaderField: "X-Lumina"), "1")
        XCTAssertTrue(request.value(forHTTPHeaderField: "Authorization")?.hasPrefix("Bearer ") == true)
        if request.url?.path == "/api/v1/me/delete" {
            XCTAssertEqual(request.httpMethod, "POST")
            let response = HTTPURLResponse(
                url: request.url!, statusCode: 409, httpVersion: nil, headerFields: nil)!
            client?.urlProtocol(self, didReceive: response, cacheStoragePolicy: .notAllowed)
            client?.urlProtocol(
                self, didLoad: Data(#"{"code":"owner_transfer_required","message":"Change the owner."}"#.utf8))
            client?.urlProtocolDidFinishLoading(self)
            return
        }
        XCTAssertEqual(request.url?.query, "version=7")
        XCTAssertEqual(request.url?.path, "/api/v1/tasks/example")
        XCTAssertEqual(request.httpMethod, "DELETE")
        let response = HTTPURLResponse(url: request.url!, statusCode: 409, httpVersion: nil, headerFields: nil)!
        client?.urlProtocol(self, didReceive: response, cacheStoragePolicy: .notAllowed)
        client?.urlProtocol(self, didLoad: Data(#"{"code":"conflict","message":"Stale"}"#.utf8))
        client?.urlProtocolDidFinishLoading(self)
    }
    override func stopLoading() {}
}

final class APITests: XCTestCase {
    func testVersionedRequestConflict() async throws {
        let config = URLSessionConfiguration.ephemeral
        config.protocolClasses = [Stub.self]
        let api = API(
            base: URL(string: "http://localhost:59162/api/v1")!, token: UUID().uuidString,
            session: URLSession(configuration: config))
        do {
            _ = try await api.deleteTask(id: "example", version: 7)
            XCTFail("Expected conflict")
        } catch let err as ServiceError { XCTAssertEqual(err.status, 409) }
    }
    func testOwnershipIsDistinctFromAnEditConflict() async throws {
        let config = URLSessionConfiguration.ephemeral
        config.protocolClasses = [Stub.self]
        let api = API(
            base: URL(string: "http://localhost:59162/api/v1")!, token: UUID().uuidString,
            session: URLSession(configuration: config))
        do {
            _ = try await api.closeAccount(.init(password: UUID().uuidString))
            XCTFail("Expected ownership requirement")
        } catch let problem as ServiceError {
            XCTAssertEqual(problem.code, "owner_transfer_required")
            XCTAssertTrue(problem.message.contains("Manage project"))
            XCTAssertTrue(problem.message.contains("Transfer ownership"))
            XCTAssertFalse(problem.message.contains("Reload"))
        }
    }
    func testEventFramingAndComments() throws {
        var event = RefreshEvent()
        let data =
            "\u{feff}: ping\r\n\r\nid: 21\r\ndata: refresh\r\n\r\ndata: other\n\ndata:refresh\n\ndata: refresh\ndata: other\n\ndata: refresh\n"
        var count = 0
        for byte in data.utf8 { if try event.consume(byte) { count += 1 } }
        XCTAssertEqual(count, 2)
    }
    func testCreateOmitsVersion() throws {
        let task = TaskInput(
            completed: false, labels: [], notes: "", priority: 1, recurrence: "none", title: "Read")
        let data = try JSONEncoder().encode(task)
        XCTAssertFalse(String(decoding: data, as: UTF8.self).contains("version"))
        XCTAssertEqual(try JSONDecoder().decode(TaskInput.self, from: data), task)
    }
}
