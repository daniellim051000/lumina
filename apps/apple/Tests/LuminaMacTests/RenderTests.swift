import LuminaCore
import SwiftUI
import XCTest

@testable import LuminaMac

@MainActor final class RenderTests: XCTestCase {
    func fixture() -> Store {
        let s = Store()
        s.loading = false
        s.loaded = true
        s.user = Profile(
            email: "demo@lumina.test", id: "fixture", name: "Avery Lin", notifications: false,
            onboarded: true,
            theme: "system", timezone: "Asia/Kuala_Lumpur", version: 1, week_start: 1)
        s.projects = [
            Project(
                color: "#327D70", id: "studio", members: [], name: "Northstar Studio", owner_id: "fixture",
                version: 1),
            Project(
                color: "#AE7446", id: "house", members: [], name: "Summer retreat", owner_id: "fixture",
                version: 1
            ),
            Project(
                color: "#8274AE", id: "reading", members: [], name: "Book club", owner_id: "fixture",
                version: 1),
        ]
        let names = [
            "Refine the welcome sequence", "Review Maya’s research notes", "Pick up film from the lab",
            "Book the train to Ipoh", "Read the last chapter of The Waves", "Send the design brief",
            "Plan the morning walk",
        ]
        for (index, title) in names.enumerated() {
            s.tasks.append(
                .init(
                    completed: index >= 5, created_by: "fixture", id: String(index),
                    labels: [
                        ["Design", "Research", "Errands", "Travel", "Reading", "Planning", "Health"][index]
                    ],
                    notes: "", priority: index < 2 ? index + 1 : 0,
                    project_id: ["studio", "studio", nil, "house", "reading", "studio", nil][index],
                    recurrence: "none", scheduled_on: s.today, title: title, version: 1))
        }
        s.projects[0].members = [.init(id: "fixture", name: "Avery Lin"), .init(id: "maya", name: "Maya Chen")]
        s.tasks[0].assignee_id = "maya"
        s.tasks[1].assignee_id = "fixture"
        s.tasks[0].in_progress = true
        s.tasks[0].due_on = s.tomorrow
        s.tasks[1].scheduled_on = s.dayString(s.calendar.date(byAdding: .day, value: -1, to: s.now)!)
        s.tasks[2].in_progress = true
        s.tasks[3].scheduled_on = s.tomorrow
        s.tasks[4].scheduled_on = nil
        s.days = [.init(completed: 2, date: s.today, focus_seconds: 1500, mood: 7, sessions: 1)]
        s.focus = Focus(
            cycle: 1, server_time: "2026-10-01T06:00:00Z",
            settings: .init(
                presets: [
                    .init(
                        interval: 4, long_seconds: 900, name: "Classic · 25 minutes", short_seconds: 300,
                        work_seconds: 1500)
                ], selected: 0, version: 1))
        s.focusTask = "0"
        return s
    }

    func journalFixture(_ s: Store, mode: String) {
        let book = s.journal
        let entries = [
            ("On the first ferry", "The water was almost still when we left the jetty.", "🌊", "Travel", 0),
            (
                "A slower kind of morning", "Ten minutes on the balcony before checking my phone.", "",
                "Rituals", 3
            ),
            (
                "Notes from the studio", "What if the first thing we showed was a blank page?", "✏️", "Design",
                24
            ),
            (
                "Things worth keeping", "The letter from Mei, a roll of film, and the postcard from June.",
                "", "Reflection", 30
            ),
            (
                "Plans for the long weekend", "Find the old trail along the ridge and pack a late lunch.",
                "🌿", "Outdoors", 48
            ),
            ("Reading list", "Finish The Waves before the next book club.", "", "Books", 73),
        ]
        book.rows = entries.enumerated().map { i, item in
            let stamp = Date().addingTimeInterval(-Double(item.4) * 3600).ISO8601Format()
            return JournalSummary(
                created_at: stamp, excerpt: item.1, favorite: i == 0 || i == 3,
                icon: item.2.isEmpty ? nil : item.2, id: journalID(), locked: i == 4, tags: [item.3],
                title: item.0, updated_at: stamp, version: 1)
        }
        var doc = JournalDocument.blank()
        let row = book.rows[0]
        doc.title = row.title
        doc.icon = row.icon
        let cover = journalID()
        doc.cover_id = cover
        doc.cover_y = 42
        let renderer = ImageRenderer(
            content: Coast().environment(\.colorScheme, mode == "dark" ? .dark : .light).frame(
                width: 1000, height: 320))
        if let img = renderer.nsImage { book.images.setObject(img, forKey: cover as NSString) }
        var intro = Block.make()
        intro.content = [
            Span(
                marks: [],
                text:
                    "The water was almost still when we left the jetty. For a few minutes the only sound was "
            ), Span(highlight: "amber", marks: ["italic"], text: "the slow rhythm of the engine"),
            Span(marks: [], text: " and a gull overhead."),
        ]
        var done = Block.make("todo", "Take a photo of the old pier")
        done.checked = true
        var note = Block.make("callout", "Leave room in the day to take the long way home.")
        note.icon = "☀️"
        var toggle = Block.make(
            "toggle", "Field recordings", children: [.make("bullet", "Ferry horn at 6:20")])
        toggle.collapsed = true
        var table = Block.make("table")
        for (i, row) in [["Place", "Time"], ["George Town", "06:20"], ["Butterworth", "06:40"]].enumerated() {
            for (j, text) in row.enumerated() {
                table.children[i].children[j].content = [.init(marks: [], text: text)]
            }
        }
        var columns = Block.make("columns")
        columns.children[0].children = [.make("h3", "Reading"), .make("paragraph", "The Waves")]
        columns.children[1].children = [
            .make("h3", "Listening"), .make("paragraph", "The slow roll of the ferry"),
        ]
        doc.blocks = [
            intro, .make("h2", "Small things I noticed"),
            .make("bullet", "Amber light on the windows across the strait."),
            .make("bullet", "A fisherman mending a net, one knot at a time."), note, done,
            .make("todo", "Send a postcard to Mei"), toggle, table, columns,
        ]
        book.current = JournalSheet(
            book,
            .init(
                backlinks: [], created_at: row.created_at, document: doc, favorite: true, id: row.id,
                links: [], locked: false, tags: ["Travel", "Penang"], updated_at: row.updated_at, version: 1))
    }
    func testJournalLayouts() async throws {
        _ = NSApplication.shared
        for mode in ["light", "dark"] {
            for name in ["Journal", "JournalNarrow"] {
                let s = fixture()
                s.theme = mode
                s.page = "Journal"
                journalFixture(s, mode: mode)
                try await render(
                    s, mode: mode, page: name, dir: ProcessInfo.processInfo.environment["LUMINA_REVIEW"])
            }
        }
    }
    func testReleaseEndpoint() {
        for setting in [
            nil, "", "$(LUMINA_API_URL)", "http://localhost:5150/api/v1", "https://127.0.0.1/api/v1",
            "https://example.test", "https://example.test/api/v1#secret", "https://example.test/api/v1/",
            "https://localhost/api/v1", "http://staging.example.test/api/v1",
        ] {
            XCTAssertNil(AppEndpoint.resolve(setting, release: true))
        }
        let hosted = "https://staging.example.test/api/v1"
        XCTAssertEqual(AppEndpoint.resolve(hosted, release: true)?.absoluteString, hosted)
        XCTAssertEqual(
            AppEndpoint.resolve(nil, release: false)?.absoluteString, "http://localhost:5150/api/v1")
    }
    func testPriorities() {
        let s = fixture()
        for (index, priority) in [2, 1, 0, 4, 3, 1, 1].enumerated() { s.tasks[index].priority = priority }
        s.workspace.sort = .priority
        s.workspace.filters.showCompleted = true
        XCTAssertEqual(s.visible.map(\.id), ["6", "1", "5", "0", "4", "3", "2"])
        XCTAssertEqual(TaskPriority.allCases.map(\.tone), ["coral", "amber", "iris", "muted"])
        XCTAssertEqual(TaskPriority.allCases.map(\.label), ["Urgent", "High", "Medium", "Low"])
    }

    func testDraftIsolationAndCountdown() async throws {
        let s = fixture()
        defer { UserDefaults.standard.removeObject(forKey: "drafts.fixture") }
        let draft = s.tasks[0].input
        s.saveDraft("task", draft)
        XCTAssertEqual(s.draft("task", as: TaskInput.self), draft)
        s.user?.id = "other"
        XCTAssertNil(s.draft("task", as: TaskInput.self))
        let base = try XCTUnwrap(instant("2026-10-01T06:00:00.123Z"))
        s.focus?.session = .init(
            duration_seconds: 1500, ends_at: "2026-10-01T06:25:00Z", id: "session", kind: "work",
            remaining_seconds: 1300, started_at: "2026-10-01T06:00:00Z", status: "active", version: 1)
        s.clockOffset = 30
        XCTAssertEqual(s.remaining(base), 1470)
        XCTAssertEqual(s.remaining(base.addingTimeInterval(1550)), 0)
        s.focus?.session?.status = "paused"
        XCTAssertEqual(s.remaining(base), 1300)
        var state = try XCTUnwrap(s.focus)
        s.apply(state)
        XCTAssertEqual(s.menuSeconds, 1300)
        state.session?.status = "active"
        s.apply(state)
        let initial = try XCTUnwrap(s.menuSeconds)
        try await Task.sleep(for: .milliseconds(1250))
        XCTAssertLessThan(try XCTUnwrap(s.menuSeconds), initial)
        state.session = nil
        s.apply(state)
        XCTAssertNil(s.menuSeconds)
        XCTAssertEqual(extractedCode("https://example.test/#verify=aa%2Bbb"), "aa+bb")
    }

    func testEditors() async throws {
        _ = NSApplication.shared
        let store = fixture()
        defer { UserDefaults.standard.removeObject(forKey: "drafts.fixture") }
        journalFixture(store, mode: "light")
        let views = [
            AnyView(TaskEditor(original: nil)), AnyView(JournalWorkspace(book: store.journal)),
            AnyView(AccountView()),
            AnyView(ProjectEditor(project: store.projects.first)), AnyView(PresetsView()),
            AnyView(TaskFilterPanel()),
            AnyView(
                TaskEditor(
                    original: nil, seed: TaskSeed(.capture("Send notes", project: "studio", day: store.today)))),
        ]
        for (index, view) in views.enumerated() {
            let host = NSHostingView(rootView: view.environment(store).frame(width: 540, height: 570))
            host.frame = NSRect(x: 0, y: 0, width: 540, height: 570)
            let window = NSWindow(
                contentRect: host.bounds, styleMask: [.borderless], backing: .buffered, defer: false)
            window.isReleasedWhenClosed = false
            window.contentView = host
            window.displayIfNeeded()
            try await Task.sleep(for: .milliseconds(120))
            host.layoutSubtreeIfNeeded()
            let rep = try XCTUnwrap(host.bitmapImageRepForCachingDisplay(in: host.bounds))
            host.cacheDisplay(in: host.bounds, to: rep)
            let data = try XCTUnwrap(rep.representation(using: .png, properties: [:]))
            XCTAssertGreaterThan(data.count, 10000)
            if let dir = ProcessInfo.processInfo.environment["LUMINA_REVIEW"] {
                try data.write(to: URL(fileURLWithPath: dir).appendingPathComponent("Editor-\(index).png"))
            }
            window.close()
        }
    }

    // Explicitly opt in against a disposable loopback account. Only operate on
    // the UUID this test creates, including during cleanup.
    private func journalRoundTrip(_ api: API) async throws {
        let id = journalID()
        var doc = JournalDocument.blank()
        doc.title = "Swift round trip"
        doc.blocks = [
            .make("toggle", "Notes", children: [.make("todo", "Remember")]), .make("columns"), .make("table"),
        ]
        var input = JournalWrite(document: doc, favorite: true, locked: false, tags: ["fixture"])
        var page = try await api.saveJournalPage(id: id, input)
        XCTAssertEqual(page.document, doc)
        do {
            input = page.input
            input.locked = true
            page = try await api.saveJournalPage(id: id, input)
            XCTAssertTrue(page.locked)
            input = page.input
            input.locked = false
            page = try await api.saveJournalPage(id: id, input)
            XCTAssertFalse(page.locked)
            let stale = input
            input = page.input
            input.document.title = "Changed"
            page = try await api.saveJournalPage(id: id, input)
            do {
                _ = try await api.saveJournalPage(id: id, stale)
                XCTFail("Stale update was accepted")
            } catch { XCTAssertEqual((error as? ServiceError)?.status, 409) }
            _ = try await api.trashJournalPage(id: id, version: page.version)
            page = try await api.journalPage(id: id)
            XCTAssertNotNil(page.deleted_at)
            page = try await api.restoreJournalPage(id: id, .init(version: page.version))
            let history = try await api.journalHistory(id: id)
            if let rev = history.items.first {
                let snapshot = try await api.journalRevision(id: id, revision: rev.id)
                page = try await api.restoreJournalRevision(
                    id: id, revision: rev.id, .init(version: page.version))
                XCTAssertEqual(page.document, snapshot.document)
            } else {
                XCTFail("No history after trash and restore")
            }
        } catch {
            try? await removeFixture(api, id: id)
            throw error
        }
        try await removeFixture(api, id: id)
    }
    private func removeFixture(_ api: API, id: String) async throws {
        var page = try await api.journalPage(id: id)
        if page.locked {
            var unlock = page.input
            unlock.locked = false
            page = try await api.saveJournalPage(id: id, unlock)
        }
        if page.deleted_at == nil {
            _ = try await api.trashJournalPage(id: id, version: page.version)
            page = try await api.journalPage(id: id)
        }
        _ = try await api.purgeJournalPage(id: id, version: page.version)
    }

    private func taskRoundTrip(_ s: Store) async throws {
        let api = s.api
        var input = TaskInput.capture("Calendar check \(UUID())", day: s.today)
        input.due_on = s.tomorrow
        let original = try await api.addTask(input)
        let id = original.id
        var version = original.version
        func updated() async throws -> PlannerTask {
            let start = ContinuousClock.now
            while s.busy && start.duration(to: .now) < .seconds(8) {
                try await Task.sleep(for: .milliseconds(25))
            }
            XCTAssertFalse(s.busy)
            XCTAssertTrue(s.error.isEmpty)
            let tasks = try await api.listTasks()
            let task = try XCTUnwrap(tasks.items.first { $0.id == id })
            XCTAssertEqual(task.version, version + 1)
            version = task.version
            return task
        }
        do {
            await s.refresh()
            XCTAssertTrue(s.visible.contains { $0.id == id })
            s.move(original, to: .progress)
            let started = try await updated()
            XCTAssertEqual(started.status, .progress)
            s.schedule(started, on: s.tomorrow)
            let moved = try await updated()
            XCTAssertEqual(moved.status, .progress)
            XCTAssertEqual(moved.scheduled_on, input.due_on)
            XCTAssertEqual(moved.due_on, input.due_on)
            s.move(moved, to: .done)
            let completed = try await updated()
            XCTAssertEqual(completed.status, .done)
            XCTAssertEqual(completed.in_progress, false)
            XCTAssertFalse(s.visible.contains { $0.id == id })
        } catch {
            _ = try? await api.deleteTask(id: id, version: version)
            throw error
        }
        _ = try await api.deleteTask(id: id, version: version)
        await s.refresh()
    }

    func testLocalDemo() async throws {
        guard let password = ProcessInfo.processInfo.environment["LUMINA_DEMO_PASSWORD"] else {
            throw XCTSkip("Set LUMINA_DEMO_PASSWORD to run against the seeded development API.")
        }
        let defaults = UserDefaults.standard
        let theme = defaults.string(forKey: "appearance")
        let id = defaults.string(forKey: "signedInID")
        defer {
            defaults.set(theme, forKey: "appearance")
            defaults.set(id, forKey: "signedInID")
        }
        let s = Store()
        if let raw = ProcessInfo.processInfo.environment["LUMINA_TEST_PORT"] {
            let port = try XCTUnwrap(UInt16(raw))
            s.api = API(base: try XCTUnwrap(URL(string: "http://127.0.0.1:\(port)/api/v1")))
        }
        let login = try await s.api.deviceLogin(.init(email: "demo@lumina.test", password: password))
        s.api.token = try XCTUnwrap(login.bearer)
        let service = s.api
        do {
            s.startSync()
            let start = ContinuousClock.now
            while (!s.loaded || s.lastEvent == nil) && start.duration(to: .now) < .seconds(5) {
                try await Task.sleep(for: .milliseconds(50))
            }
            XCTAssertNotNil(s.lastEvent)
            XCTAssertTrue(s.loaded)
            XCTAssertEqual(s.days.count, 30)
            XCTAssertFalse(s.tasks.isEmpty)
            XCTAssertFalse(s.projects.isEmpty)
            let summaries = try await service.journalPages()
            XCTAssertFalse(summaries.items.isEmpty)
            if let first = summaries.items.first {
                let page = try await service.journalPage(id: first.id)
                XCTAssertEqual(page.id, first.id)
                XCTAssertEqual(page.document.schema_version, 1)
                let templates = try await service.journalTemplates()
                XCTAssertEqual(templates.items.filter(\.built_in).count, 6)
                let parsed = try await service.parseJournalMarkdown(
                    .init(markdown: "## Heading\n\n- [ ] Test"))
                XCTAssertTrue(parsed.blocks.contains { $0.kind == "todo" })
                let markdown = try await service.exportJournalPage(id: first.id, format: "md")
                XCTAssertFalse(markdown.isEmpty)
                let bundle = try await service.exportJournalPage(id: first.id, format: "zip")
                XCTAssertTrue(bundle.starts(with: [0x50, 0x4b]))
            }
            if ProcessInfo.processInfo.environment["LUMINA_JOURNAL_ROUNDTRIP"] == "1" {
                try await journalRoundTrip(service)
            }
            XCTAssertNotNil(s.preset)
            _ = try await service.devices()
            _ = try await service.listInvites()
            let shared = try XCTUnwrap(s.tasks.first { $0.project_id != nil })
            _ = try await service.comments(id: shared.id)
            if ProcessInfo.processInfo.environment["LUMINA_TASK_ROUNDTRIP"] == "1" {
                try await taskRoundTrip(s)
            }
            s.loading = false
            if let dir = ProcessInfo.processInfo.environment["LUMINA_REVIEW"] {
                _ = NSApplication.shared
                for mode in ["light", "dark"] {
                    s.theme = mode
                    try await render(s, mode: mode, page: "Integrated", dir: dir)
                }
            }
        } catch {
            s.stopSync()
            _ = try? await service.logout()
            throw error
        }
        s.stopSync()
        let response = try await service.logout()
        XCTAssertTrue(response.ok)
    }

    func testShell() async throws {
        _ = NSApplication.shared
        let dir = ProcessInfo.processInfo.environment["LUMINA_REVIEW"]
        for mode in ["light", "dark"] {
            for page in [
                "List", "Daily", "Board", "BoardOpen", "BoardNarrow", "Calendar", "Week", "CalendarNarrow",
                "Login", "Narrow", "Offline", "Focus", "Journal", "Insights", "Completed",
            ] {
                let s = fixture()
                s.theme = mode
                if page == "Journal" { journalFixture(s, mode: mode) }
                if page == "Login" { s.user = nil }
                if page == "Daily" { s.workspace.daily = true }
                if page.hasPrefix("Board") { s.workspace.layout = .board }
                if page == "Board" || page == "Completed" { s.workspace.filters.showCompleted = true }
                if page.hasPrefix("Calendar") || page == "Week" {
                    s.workspace.layout = .calendar
                    s.workspace.week = page == "Week"
                    s.workspace.filters.showCompleted = true
                    s.workspace.drawer = true
                    let month = try XCTUnwrap(s.calendar.dateInterval(of: .month, for: s.now))
                    for (offset, title) in [
                        (1, "Team breakfast"), (3, "Review wireframes"), (7, "Studio visit"),
                        (8, "Check proofs"), (8, "Print postcards"), (10, "Walk the coast"),
                        (14, "Book club"), (16, "Record interview"), (18, "Send photos"),
                        (21, "Collect keys"), (22, "Test the prototype"), (25, "Call Maya"),
                    ] {
                        let date = try XCTUnwrap(
                            s.calendar.date(byAdding: .day, value: offset, to: month.start))
                        s.tasks.append(
                            .init(
                                completed: offset.isMultiple(of: 3), created_by: "fixture", id: title,
                                in_progress: offset.isMultiple(of: 2), labels: [], notes: "", priority: 0,
                                recurrence: "none", scheduled_on: s.dayString(date), title: title, version: 1))
                    }
                }
                if page == "Narrow" {
                    s.tasks[0].title = String(repeating: "Very long project title ", count: 8)
                }
                if page == "Offline" {
                    s.syncError = "Unable to sync. Your open drafts stay on this Mac."
                    s.tasks = []
                }
                if ["Focus", "Journal", "Insights"].contains(page) { s.page = page }
                try await render(s, mode: mode, page: page, dir: dir)
            }
        }
    }
    private func render(_ s: Store, mode: String, page: String, dir: String?) async throws {
        let size = NSSize(
            width: page.hasSuffix("Narrow") || page == "Completed" ? 560 : 1280, height: 840)
        let view = Shell().environment(s).environment(\.colorScheme, mode == "dark" ? .dark : .light)
            .frame(width: size.width, height: size.height)
        let host = NSHostingView(rootView: view)
        let window = NSWindow(
            contentRect: .init(origin: .zero, size: size), styleMask: [.borderless], backing: .buffered,
            defer: false)
        window.isReleasedWhenClosed = false
        window.appearance = NSAppearance(named: mode == "dark" ? .darkAqua : .aqua)
        window.contentView = host
        window.displayIfNeeded()
        try await Task.sleep(for: .milliseconds(100))
        host.layoutSubtreeIfNeeded()
        let rep = try XCTUnwrap(host.bitmapImageRepForCachingDisplay(in: host.bounds))
        host.cacheDisplay(in: host.bounds, to: rep)
        let data = try XCTUnwrap(rep.representation(using: .png, properties: [:]))
        XCTAssertGreaterThan(data.count, 10000)
        if let dir {
            try data.write(to: URL(fileURLWithPath: dir).appendingPathComponent("\(page)-\(mode).png"))
        }
        window.close()
    }
}
