import Foundation
import LuminaCore
import XCTest

final class JournalContractTests: XCTestCase {
    func testPortableJournalFixtureSurvivesNativeEdit() throws {
        let repository = (0..<5).reduce(URL(fileURLWithPath: #filePath)) { url, _ in
            url.deletingLastPathComponent()
        }
        let data = try Data(contentsOf: repository.appendingPathComponent("contracts/fixtures/journal-v1.json"))
        let decoder = JSONDecoder()
        let document = try decoder.decode(JournalDocument.self, from: data)
        XCTAssertEqual(document.schema_version, 1)
        XCTAssertEqual(document.blocks.map(\.kind), ["h2", "paragraph", "toggle", "image", "table", "columns"])
        XCTAssertEqual(document.blocks[1].content.first?.text, "海風 ")
        XCTAssertEqual(document.blocks[1].content.first?.marks, ["bold"])
        XCTAssertNotNil(document.blocks[1].content.last?.page_id)
        XCTAssertEqual(document.blocks[2].children.first?.checked, true)
        XCTAssertEqual(document.blocks[3].asset_id, document.cover_id)
        XCTAssertEqual(document.blocks[4].children[1].children[0].content.first?.text, "Harbour")
        XCTAssertEqual(document.blocks[5].children.count, 2)
        var edited = document
        edited.title = "Ferry notes"
        edited.blocks[2].children[0].checked = false
        let payload = JournalWrite(document: edited, favorite: true, locked: false, tags: ["sea"], version: 3)
        let roundTrip = try decoder.decode(JournalWrite.self, from: JSONEncoder().encode(payload))
        XCTAssertEqual(roundTrip, payload)
        XCTAssertEqual(document.blocks[2].children.first?.checked, true)
        XCTAssertEqual(document.blocks[2].children.first?.id, roundTrip.document.blocks[2].children.first?.id)
    }
}
