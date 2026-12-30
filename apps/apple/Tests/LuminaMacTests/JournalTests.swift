import LuminaCore
import SwiftUI
import XCTest

@testable import LuminaMac

private final class JournalTransport: URLProtocol {
    static let lock = NSLock()
    static var requests: [URLRequest] = []
    static var writes: [JournalWrite] = []
    static var conflicts = false
    static var sample: JournalPage!
    override class func canInit(with request: URLRequest) -> Bool { true }
    override class func canonicalRequest(for request: URLRequest) -> URLRequest { request }
    override func stopLoading() {}
    override func startLoading() {
        let url = request.url!
        XCTAssertEqual(request.value(forHTTPHeaderField: "Authorization"), "Bearer journal-fixture")
        let enc = JSONEncoder()
        var status = 200
        let data: Data = Self.lock.withLock {
            Self.requests.append(request)
            var page = Self.sample!
            if request.httpMethod == "PUT" {
                XCTAssertEqual(request.value(forHTTPHeaderField: "X-Lumina"), "1")
                var bytes = request.httpBody ?? Data()
                if let stream = request.httpBodyStream {
                    stream.open()
                    defer { stream.close() }
                    var buf = [UInt8](repeating: 0, count: 4096)
                    while true {
                        let count = stream.read(&buf, maxLength: buf.count)
                        if count <= 0 { break }
                        bytes.append(contentsOf: buf.prefix(count))
                    }
                }
                guard let input = try? JSONDecoder().decode(JournalWrite.self, from: bytes) else {
                    XCTFail("Bad journal payload")
                    return Data()
                }
                Self.writes.append(input)
                if Self.conflicts {
                    status = 409
                    return Data()
                }
                page.document = input.document
                page.version = (input.version ?? 0) + 1
                page.id = url.lastPathComponent
                Self.sample = page
            } else if url.lastPathComponent == "pages" {
                let more = url.query?.contains("cursor=next") == true
                if more { page.id = journalID() }
                return try! enc.encode(
                    JournalSummaries(items: [page.summary], next_cursor: more ? nil : "next"))
            } else if url.lastPathComponent == "assets" {
                XCTAssertEqual(request.httpMethod, "POST")
                XCTAssertEqual(request.value(forHTTPHeaderField: "Content-Type"), "image/png")
                XCTAssertEqual(request.value(forHTTPHeaderField: "X-Lumina"), "1")
                return try! enc.encode(JournalAsset(height: 10, id: journalID(), width: 10))
            } else if url.lastPathComponent == "markdown" {
                var doc = JournalDocument.blank()
                doc.blocks = [.make("h2", "Parsed title"), .make("todo", "Parsed item")]
                return try! enc.encode(doc)
            }
            return try! enc.encode(page)
        }
        if request.httpMethod == "PUT" { Thread.sleep(forTimeInterval: 0.12) }
        client?.urlProtocol(
            self,
            didReceive: HTTPURLResponse(url: url, statusCode: status, httpVersion: nil, headerFields: nil)!,
            cacheStoragePolicy: .notAllowed)
        client?.urlProtocol(self, didLoad: data)
        client?.urlProtocolDidFinishLoading(self)
    }
}
@MainActor final class JournalTests: XCTestCase {
    func testReadingStatsIncludeTitleAndIgnoreStructuralSeparators() {
        var page = JournalDocument.blank()
        page.title = "雨"
        XCTAssertEqual(page.readingStats, "1 word   ·   1 character   ·   1 min read")
        page.blocks = [.make("toggle", "a", children: [.make("paragraph", "b c")])]
        XCTAssertEqual(page.readingStats, "4 words   ·   5 characters   ·   1 min read")
    }
    func testHistoryRestoresTheSelectedRangeInADraft() async throws {
        let store = fixture()
        let book = store.journal
        var initial = JournalTransport.lock.withLock { JournalTransport.sample! }
        initial.document.blocks = [.make("paragraph", "Listen to the harbour")]
        let first = JournalSheet(book, initial)
        first.lastPosition = JournalFocus(id: initial.document.blocks[0].id, offset: 7, length: 2)
        var destination = initial
        destination.id = journalID()
        let second = JournalSheet(book, destination)
        book.current = first
        book.pending = [first.id: first, second.id: second]
        await book.navigate(to: second.id)
        XCTAssertTrue(book.current === second)
        await book.travel(backward: true)
        XCTAssertTrue(book.current === first)
        XCTAssertEqual(first.focus?.offset, 7)
        XCTAssertEqual(first.focus?.length, 2)
        XCTAssertEqual(first.focus?.id, initial.document.blocks[0].id)
        await book.travel(backward: false)
        XCTAssertTrue(book.current === second)
        book.clear(book.owner)
        XCTAssertTrue(book.forward.isEmpty && book.back.isEmpty)
    }

    func fixture() -> Store {
        let s = Store()
        let cfg = URLSessionConfiguration.ephemeral
        cfg.protocolClasses = [JournalTransport.self]
        s.api = API(
            base: URL(string: "https://journal.test/api/v1")!, token: "journal-fixture",
            session: URLSession(configuration: cfg))
        s.user = Profile(
            email: "fixture@example.test", id: journalID(), name: "Fixture", notifications: false,
            onboarded: true, theme: "system", timezone: "Asia/Kuala_Lumpur", version: 1, week_start: 1)
        s.journal.connect(s)
        let time = Date().ISO8601Format()
        JournalTransport.lock.withLock {
            JournalTransport.requests = []
            JournalTransport.writes = []
            JournalTransport.conflicts = false
            JournalTransport.sample = JournalPage(
                backlinks: [], created_at: time, document: .blank(), favorite: false, id: journalID(),
                links: [], locked: false, tags: [], updated_at: time, version: 2)
        }
        return s
    }
    func testPaginationAutosaveAndConflict() async throws {
        let s = fixture()
        let book = s.journal
        defer { book.clear(book.owner) }
        book.query = "harbour"
        await book.refresh()
        let page = try XCTUnwrap(book.current)
        XCTAssertEqual(book.cursor, "next")
        await book.refresh(more: true)
        XCTAssertEqual(book.rows.count, 2)
        XCTAssertTrue(
            JournalTransport.lock.withLock {
                JournalTransport.requests.first?.url?.query?.contains("q=harbour") == true
            })
        page.bind(\.title).wrappedValue = "First"
        let start = Date()
        while !page.saving && Date().timeIntervalSince(start) < 2 {
            try await Task.sleep(for: .milliseconds(10))
        }
        XCTAssertTrue(page.saving)
        page.bind(\.title).wrappedValue = "Second"
        await page.save()
        try await Task.sleep(for: .milliseconds(220))
        XCTAssertEqual(page.doc.title, "Second")
        XCTAssertTrue(page.dirty)
        let recovery = JournalBook()
        recovery.connect(s)
        XCTAssertEqual(recovery.current?.doc.title, "Second")
        XCTAssertEqual(recovery.current?.data.version, 3)
        try await Task.sleep(for: .milliseconds(1250))
        XCTAssertFalse(page.dirty)
        XCTAssertEqual(
            JournalTransport.lock.withLock { JournalTransport.writes.compactMap(\.version) }, [2, 3])
        JournalTransport.lock.withLock { JournalTransport.conflicts = true }
        page.bind(\.title).wrappedValue = "Local only"
        await page.save()
        XCTAssertTrue(page.conflict)
        await book.refresh()
        XCTAssertEqual(book.current?.doc.title, "Local only")
        await book.select(page.id, discard: true)
        XCTAssertEqual(book.current?.doc.title, "Second")
        XCTAssertTrue(book.pending.isEmpty)
        book.new()
        let newPage = try XCTUnwrap(book.current)
        XCTAssertFalse(newPage.dirty)
        newPage.bind(\.title).wrappedValue = "Draft"
        await newPage.save()
        XCTAssertNil(JournalTransport.lock.withLock { JournalTransport.writes.last?.version })
        let key = book.owner
        book.clear(key)
        let fresh = JournalBook()
        fresh.connect(s)
        XCTAssertTrue(fresh.pending.isEmpty)
    }
    func testUploadAndCanonicalFixture() async throws {
        let s = fixture()
        let book = s.journal
        defer { book.clear(book.owner) }
        let path = URL(fileURLWithPath: #filePath).deletingLastPathComponent().appendingPathComponent(
            "../../../../contracts/fixtures/journal-v1.json")
        let fixture = try JSONDecoder().decode(JournalDocument.self, from: Data(contentsOf: path))
        book.new(fixture)
        let page = try XCTUnwrap(book.current)
        XCTAssertTrue(
            Set(fixture.blocks.flattened().map(\.id)).isDisjoint(with: page.doc.blocks.flattened().map(\.id)))
        XCTAssertEqual(fixture.blocks.flattened().map(\.content), page.doc.blocks.flattened().map(\.content))
        let image = NSBitmapImageRep(
            bitmapDataPlanes: nil, pixelsWide: 10, pixelsHigh: 10, bitsPerSample: 8, samplesPerPixel: 4,
            hasAlpha: true, isPlanar: false, colorSpaceName: .deviceRGB, bytesPerRow: 0, bitsPerPixel: 0)
        let data = try XCTUnwrap(image?.representation(using: .png, properties: [:]))
        page.upload(data, after: page.doc.blocks.last?.id)
        try await Task.sleep(for: .milliseconds(150))
        XCTAssertEqual(page.doc.blocks.last?.kind, "image")
        XCTAssertNotNil(page.doc.blocks.last?.asset_id)
        page.upload(data, after: nil, cover: true)
        try await Task.sleep(for: .milliseconds(150))
        XCTAssertNotEqual(page.doc.cover_id, fixture.cover_id)
    }
    func testLegacyDraftRecoveryAndCopy() async throws {
        let s = fixture()
        let key = "journal.new"
        let owner = s.journal.owner
        defer {
            s.journal.clear(owner)
            UserDefaults.standard.removeObject(forKey: "drafts." + owner)
        }
        s.saveDraft(key, EntryInput(body: "## Original", tags: ["reflection"], version: 2))
        s.journal = JournalBook()
        s.journal.connect(s)
        let book = s.journal
        XCTAssertEqual(book.legacy, [key])
        book.recover(key)
        try await Task.sleep(for: .milliseconds(100))
        let sheet = try XCTUnwrap(book.current)
        XCTAssertEqual(sheet.doc.blocks.map(\.kind), ["h2", "todo"])
        XCTAssertEqual(sheet.data.tags, ["reflection"])
        XCTAssertNotNil(s.draft(key, as: EntryInput.self))
        await sheet.save()
        XCTAssertNil(s.draft(key, as: EntryInput.self))
        sheet.bind(\.title).wrappedValue = "Unsaved"
        JournalTransport.lock.withLock { JournalTransport.conflicts = true }
        await sheet.save()
        XCTAssertTrue(sheet.conflict)
        sheet.duplicate()
        let copy = try XCTUnwrap(book.current)
        XCTAssertNotEqual(copy.id, sheet.id)
        XCTAssertNotEqual(copy.doc.blocks[0].id, sheet.doc.blocks[0].id)
        XCTAssertTrue(copy.dirty)
        XCTAssertNil(copy.data.input.version)
        XCTAssertNotNil(book.pending[sheet.id])
        JournalTransport.lock.withLock { JournalTransport.conflicts = false }
        await copy.save()
        XCTAssertTrue(book.pending.isEmpty)
    }
    func testBlockIdentityMovesAndLock() async throws {
        let book = JournalBook()
        book.new()
        let sheet = try XCTUnwrap(book.current)
        let a = Block.make("toggle", "Goal", children: [.make("todo", "Item")])
        let b = Block.make("paragraph", "B")
        let c = Block.make("paragraph", "C")
        sheet.edit { $0 = [a, b, c] }
        sheet.select(a.id)
        sheet.select(b.id, extend: true)
        sheet.move(sheet.selected, to: c.id, after: true)
        XCTAssertEqual(sheet.doc.blocks.map(\.id), [c.id, a.id, b.id])
        sheet.move([a.id], to: a.children[0].id, after: true)
        XCTAssertEqual(sheet.doc.blocks[1], a)
        sheet.indent(b.id, out: false)
        XCTAssertEqual(sheet.doc.blocks[1].children.last?.id, b.id)
        sheet.indent(b.id, out: true)
        XCTAssertEqual(sheet.doc.blocks.last?.id, b.id)
        let copy = a.copyBlock()
        XCTAssertNotEqual(copy.id, a.id)
        XCTAssertNotEqual(copy.children[0].id, a.children[0].id)
        sheet.data.locked = true
        sheet.delete(a.id)
        XCTAssertEqual(sheet.doc.blocks.count, 3)
    }

    func testJournalLinks() {
        XCTAssertNil(journalURL("javascript:alert(1)"))
        XCTAssertNil(journalURL("https://user:secret@example.org"))
        XCTAssertNotNil(journalURL("https://example.org/journal"))
        XCTAssertNotNil(journalURL("mailto:test@example.org"))
        XCTAssertEqual(
            journalURL("mailto:test@example.org?subject=Meeting")?.absoluteString,
            "mailto:test@example.org?subject=Meeting")
        XCTAssertNil(journalURL("mailto:"))
        XCTAssertNil(journalURL("mailto:?subject=Meeting"))
        XCTAssertNil(journalURL("mailto://example.org/test"))
    }
    func testNativeTypingKeyboardPointerAndPaste() async throws {
        _ = NSApplication.shared
        let s = fixture()
        let book = s.journal
        defer { book.clear(book.owner) }
        book.new()
        let sheet = try XCTUnwrap(book.current)
        let host = NSHostingView(rootView: JournalHarness(sheet: sheet).frame(width: 550, height: 360))
        let window = NSWindow(
            contentRect: .init(x: 0, y: 0, width: 550, height: 360), styleMask: [.borderless],
            backing: .buffered, defer: false)
        window.isReleasedWhenClosed = false
        window.contentView = host
        defer { window.close() }
        func settle() async throws {
            try await Task.sleep(for: .milliseconds(55))
            host.layoutSubtreeIfNeeded()
        }
        func views(_ root: NSView) -> [JournalTextView] {
            if let v = root as? JournalTextView { return [v] }
            return root.subviews.flatMap(views)
        }
        func key(
            _ v: JournalTextView, _ code: UInt16, _ flags: NSEvent.ModifierFlags = [], _ text: String = ""
        ) {
            v.keyDown(
                with: NSEvent.keyEvent(
                    with: .keyDown, location: .zero, modifierFlags: flags, timestamp: 0,
                    windowNumber: window.windowNumber, context: nil, characters: text,
                    charactersIgnoringModifiers: text, isARepeat: false, keyCode: code)!)
        }
        try await settle()
        let v = try XCTUnwrap(views(host).first)
        XCTAssertTrue(window.makeFirstResponder(v))
        func type(_ value: String) {
            for c in value { v.insertText(String(c), replacementRange: v.selectedRange()) }
        }
        v.setMarkedText(
            "# ", selectedRange: .init(location: 2, length: 0), replacementRange: v.selectedRange())
        XCTAssertTrue(v.hasMarkedText())
        XCTAssertEqual(sheet.doc.blocks.first?.kind, "paragraph")
        v.insertText("海", replacementRange: v.markedRange())
        try await settle()
        XCTAssertEqual(sheet.doc.blocks.first?.text, "海")
        XCTAssertFalse(sheet.marked)
        v.setSelectedRange(.init(location: 0, length: 1))
        type("# ")
        try await settle()
        XCTAssertEqual(sheet.doc.blocks.first?.kind, "h1")
        XCTAssertEqual(v.string, "")
        type("Sea **wind**")
        try await settle()
        XCTAssertEqual(v.string, "Sea wind")
        XCTAssertEqual(sheet.doc.blocks.first?.content.last?.marks, ["bold"])
        v.setSelectedRange(.init(location: 0, length: 3))
        key(v, 34, .command, "i")
        try await settle()
        XCTAssertEqual(v.selectedRange(), NSRange(location: 0, length: 3))
        XCTAssertEqual(sheet.doc.blocks.first?.content.first?.marks, ["italic"])
        let event = NSEvent.mouseEvent(
            with: .leftMouseDown, location: v.convert(NSPoint(x: 10, y: 12), to: nil),
            modifierFlags: [.shift], timestamp: 1, windowNumber: window.windowNumber, context: nil,
            eventNumber: 1, clickCount: 1, pressure: 1)!
        v.setSelectedRange(.init(location: 4, length: 0))
        key(v, 36)
        try await settle()
        XCTAssertEqual(sheet.doc.blocks.map(\.text), ["Sea ", "wind"])
        let next = try XCTUnwrap(views(host).first { $0.block.id == sheet.doc.blocks.last?.id })
        sheet.select(next.block.id)
        v.mouseDown(with: event)
        XCTAssertEqual(sheet.selected.count, 2)
        sheet.selected = []
        key(next, 51)
        try await settle()
        XCTAssertEqual(sheet.doc.blocks.count, 1)
        key(v, 6, .command, "z")
        try await settle()
        XCTAssertEqual(sheet.doc.blocks.count, 2)
        key(v, 6, [.command, .shift], "z")
        try await settle()
        XCTAssertEqual(sheet.doc.blocks.count, 1)
        window.makeFirstResponder(v)
        v.setSelectedRange(.init(location: 0, length: v.string.utf16.count))
        type("/td")
        try await settle()
        XCTAssertTrue(v.palette.open)
        XCTAssertNotNil(v.tools?.superview)
        XCTAssertEqual(v.palette.choices.first?.id, "todo")
        key(v, 125)
        key(v, 126)
        key(v, 36)
        try await settle()
        XCTAssertEqual(sheet.doc.blocks.first?.kind, "todo")
        XCTAssertEqual(book.recent.first, "todo")
        // Click the actual checkbox laid out immediately to the left of the text.
        let point = v.convert(NSPoint(x: -16, y: 11), to: nil)
        let target = host.hitTest(point)
        let button = try XCTUnwrap(target as? JournalCheck.Button)
        button.performClick(nil)
        try await settle()
        XCTAssertTrue(sheet.doc.blocks.first?.checked == true)
        window.makeFirstResponder(v)
        type("[[")
        try await Task.sleep(for: .milliseconds(210))
        XCTAssertEqual(
            v.palette.choices.first?.id, JournalTransport.lock.withLock { JournalTransport.sample.id })
        key(v, 36)
        try await settle()
        XCTAssertNotNil(sheet.doc.blocks.first?.content.first?.page_id)
        sheet.data.links[0].title = "Renamed"
        try await settle()
        XCTAssertEqual(v.string, "Renamed ")
        sheet.data.links = []
        try await settle()
        XCTAssertEqual(v.string, "Unavailable page ")
        v.setSelectedRange(NSRange(location: 0, length: v.string.utf16.count))
        v.insertText("Sample text", replacementRange: v.selectedRange())
        try await settle()
        XCTAssertEqual(v.string, "Sample text")
        v.selectedRanges = [
            NSValue(range: NSRange(location: 0, length: 3)), NSValue(range: NSRange(location: 7, length: 4)),
        ]
        v.toggle("underline")
        try await settle()
        XCTAssertEqual(v.selectedRanges.count, 2)
        XCTAssertEqual(
            sheet.doc.blocks.first?.content.filter { $0.marks.contains("underline") }.map(\.text),
            ["Sam", "text"])
        v.setSelectedRange(NSRange(location: v.string.utf16.count, length: 0))
        let pb = NSPasteboard.withUniqueName()
        defer { pb.releaseGlobally() }
        pb.setString("## Parsed title\n- [ ] Parsed item", forType: .string)
        XCTAssertTrue(v.receive(pb))
        try await settle()
        XCTAssertEqual(sheet.doc.blocks.suffix(2).map(\.kind), ["h2", "todo"])
    }
}
private struct JournalHarness: View {
    let sheet: JournalSheet
    var body: some View {
        JournalStack(sheet: sheet, blocks: sheet.doc.blocks, compact: true).padding(48).overlay {
            JournalOverlay(sheet: sheet)
        }
    }
}
