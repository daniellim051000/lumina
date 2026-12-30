import LuminaCore
import XCTest

@testable import LuminaMac

@MainActor final class TaskWorkspaceTests: XCTestCase {
    struct Fixture: Decodable {
        var today: String
        var user: String
        var tasks: [PlannerTask]
        var expected: [String: [String]]
    }

    func fixture() throws -> Fixture {
        let url = URL(fileURLWithPath: #filePath).deletingLastPathComponent()
            .appendingPathComponent("../../../../contracts/fixtures/tasks-v1.json").standardizedFileURL
        return try JSONDecoder().decode(Fixture.self, from: Data(contentsOf: url))
    }

    func testSharedCases() throws {
        let f = try fixture()
        for (key, expected) in f.expected {
            var w = TaskWorkspace()
            w.grouping = .none
            switch key {
            case "date": break
            case "priority": w.sort = .priority
            case "deadline": w.sort = .deadline
            case "title": w.sort = .title
            case "newest": w.sort = .newest
            case "today": w.filters.date = .today
            case "upcoming": w.filters.date = .upcoming
            case "overdue": w.filters.date = .overdue
            case "no_date": w.filters.date = .undated
            case "in_progress": w.filters.status = .progress
            case "done": w.filters.status = .done
            case "personal": w.scope = .personal
            case "studio_field", "studio_nursery":
                w.scope = .project("studio")
                w.search = key == "studio_field" ? "Field" : "Nursery"
            default: XCTFail("Unknown fixture \(key)")
            }
            let items = w.results(f.tasks, today: f.today, tomorrow: "2026-12-31", user: f.user)
            XCTAssertEqual(items.map(\.id), expected, key)
        }
    }

    func testIntersectingFiltersAndGrouping() throws {
        let f = try fixture()
        var w = TaskWorkspace()
        func results() -> [PlannerTask] {
            w.results(f.tasks, today: f.today, tomorrow: "2026-12-31", user: f.user)
        }
        let groups = w.groups(results(), today: f.today, projects: [], members: [])
        XCTAssertEqual(groups.map(\.name), ["Overdue", "Today", "Upcoming", "No date"])
        XCTAssertEqual(groups.map { $0.tasks.count }, [1, 2, 2, 1])
        for grouping in TaskGrouping.allCases {
            w.grouping = grouping
            let tasks = w.groups(results(), today: f.today, projects: [], members: []).flatMap(\.tasks)
            XCTAssertEqual(tasks.map(\.id).sorted(), results().map(\.id).sorted())
        }
        w.filters.date = .range
        w.filters.start = f.today
        w.filters.end = "2026-12-31"
        XCTAssertEqual(results().map(\.id), ["f", "b", "c"])
        w.filters.date = .tomorrow
        w.filters.assignment = .member("sam")
        w.search = "NURSERY"
        XCTAssertEqual(results().map(\.id), ["c"])
        w.search = ""
        w.filters.date = .all
        w.filters.labels = ["Field", "Errands"]
        XCTAssertTrue(results().isEmpty)
        w.filters.assignment = .me
        XCTAssertEqual(results().map(\.id), ["b"])
        w.filters.assignment = .unassigned
        XCTAssertEqual(results().map(\.id), ["a", "d"])
        w.filters.priority = 0
        XCTAssertEqual(results().map(\.id), ["d"])
        w.filters.status = .done
        XCTAssertTrue(w.filters.showCompleted)
        w.filters.showCompleted = false
        XCTAssertEqual(w.filters.status, .open)
        w.filters.showCompleted = true
        XCTAssertEqual(w.filters.status, .all)
    }

    func testEditsAndDrops() throws {
        let f = try fixture()
        let task = f.tasks[1]
        var input = task.input
        XCTAssertEqual(input.in_progress, true)
        input.status = .done
        XCTAssertTrue(input.completed)
        XCTAssertEqual(input.in_progress, false)
        input.status = .todo
        XCTAssertEqual(input.in_progress, false)
        XCTAssertFalse(input.completed)
        input.status = .progress
        XCTAssertEqual(input, task.input)
        var old = task
        old.in_progress = nil
        old.created_at = nil
        XCTAssertEqual(old.status, .todo)
        old.in_progress = true
        old.completed = true
        XCTAssertEqual(old.status, .done)
        XCTAssertEqual(old.input.in_progress, false)
        let store = Store()
        store.tasks = [task]
        let payload = store.drag(task)
        XCTAssertEqual(store.dropped([payload]), task)
        store.tasks[0].version += 1
        XCTAssertNil(store.dropped([payload]))
        store.schedule(task, on: "2027-01-02")
        guard case .task(let t, let seed) = store.panel else { return XCTFail("Expected manual resolution") }
        XCTAssertEqual(t, task)
        XCTAssertEqual(seed?.input.due_on, task.due_on)
        XCTAssertTrue(seed?.input.pastDeadline == true)
        XCTAssertFalse(store.busy)
    }

    func testCalendarBoundariesDraftsAndScope() throws {
        let s = Store()
        let id = UUID().uuidString
        defer { UserDefaults.standard.removeObject(forKey: "drafts." + id) }
        s.user = .init(
            email: "a@example.test", id: id, name: "A", notifications: false, onboarded: true,
            theme: "system", timezone: "Asia/Kuala_Lumpur", version: 1, week_start: 1)
        let date = try XCTUnwrap(instant("2026-12-31T18:00:00Z"))
        XCTAssertEqual(s.dayString(date), "2027-01-01")
        s.workspace.week = true
        let days = s.workspace.calendarDays(s.calendar, now: date).map(s.dayString)
        XCTAssertEqual(days.count, 7)
        XCTAssertEqual(days.first, "2026-12-28")
        s.user?.week_start = 0
        s.workspace.week = false
        let month = s.workspace.calendarDays(s.calendar, now: date).map(s.dayString)
        XCTAssertEqual(month.first, "2026-12-27")
        XCTAssertEqual(month.last, "2027-02-06")
        for key in ["Today", "Upcoming", "Inbox", "studio"] { s.saveDraft("quick." + key, "Remember") }
        s.saveDraft("quick.empty", "  ")
        XCTAssertEqual(s.recoverable.count, 4)
        XCTAssertEqual(s.recoverable.first { $0.key == "quick.Upcoming" }?.input.scheduled_on, s.tomorrow)
        XCTAssertEqual(s.recoverable.first { $0.key == "quick.studio" }?.input.project_id, "studio")
        XCTAssertNil(s.recoverable.first { $0.key == "quick.Inbox" }?.input.scheduled_on)
        s.setInlineTitle("Call the doctor", project: nil)
        XCTAssertEqual(s.inlineTitle(project: "studio"), "")
        s.setInlineTitle("Send the outline", project: "studio")
        XCTAssertEqual(s.inlineTitle(project: nil), "Call the doctor")
        s.setInlineTitle("", project: nil)
        XCTAssertEqual(s.inlineTitle(project: "studio"), "Send the outline")
        s.user?.id = "other-" + id
        XCTAssertTrue(s.recoverable.isEmpty)
        XCTAssertEqual(s.inlineTitle(project: "studio"), "")
        s.workspace.layout = .board
        s.workspace.search = "field"
        s.showProject(
            .init(color: "#ffffff", id: "studio", members: [], name: "Studio", owner_id: id, version: 1))
        s.navigate("Journal")
        s.navigate("Tasks")
        XCTAssertEqual(s.workspace.layout, .board)
        XCTAssertEqual(s.workspace.search, "field")
        s.newTask(day: s.today)
        guard case .task(_, let seed) = s.panel else { return XCTFail() }
        XCTAssertEqual(seed?.input.project_id, "studio")
        XCTAssertEqual(seed?.input.scheduled_on, s.today)
        XCTAssertNil(TaskInput.capture().project_id)
        XCTAssertNil(TaskInput.capture().scheduled_on)
        s.projects = []
        s.reconcileScope()
        XCTAssertEqual(s.workspace.scope, .all)
        XCTAssertFalse(s.canAccess(seed?.input.project_id))
    }

    func testDailyCountAndVisibleBulkCandidates() throws {
        let s = Store()
        s.tasks = try fixture().tasks
        for index in s.tasks.indices {
            s.tasks[index].scheduled_on = nil
            s.tasks[index].due_on = nil
        }
        s.tasks[0].due_on = s.today
        s.tasks[1].scheduled_on = "2000-01-01"
        s.tasks[1].due_on = s.tomorrow
        s.tasks[4].scheduled_on = s.today
        s.workspace.filters.showCompleted = true
        s.workspace.search = "Bicycle"
        XCTAssertEqual(s.todayCount, 2)
        func candidates() -> [String] {
            let groups = s.workspace.groups(s.visible, today: s.today, projects: [], members: [])
            return s.workspace.bulkCandidates(groups).map(\.id)
        }
        XCTAssertEqual(candidates(), ["a"])
        s.workspace.search = ""
        XCTAssertFalse(candidates().contains("e"))
        s.workspace.collapsed.insert("Date.1")
        XCTAssertFalse(candidates().contains("a"))
        XCTAssertTrue(candidates().contains("b"))
        s.workspace.layout = .board
        XCTAssertTrue(candidates().isEmpty)
    }

    func testExistingDraftIsReviewedAndNeverMovedSilently() throws {
        let s = Store()
        let id = UUID().uuidString
        s.user = .init(
            email: "a@example.test", id: id, name: "A", notifications: false, onboarded: true,
            theme: "system", timezone: "UTC", version: 1, week_start: 1)
        defer { UserDefaults.standard.removeObject(forKey: "drafts." + id) }
        let task = try fixture().tasks[0]
        s.tasks = [task]
        var draft = task.input
        draft.notes = "Private notes"
        s.saveDraft("task.a", draft)
        s.move(task, to: .progress)
        guard case .task(_, let proposal) = s.panel else { return XCTFail("Draft was ignored") }
        XCTAssertEqual(proposal?.input.notes, draft.notes)
        XCTAssertEqual(proposal?.input.status, .progress)
        XCTAssertFalse(s.busy)
        XCTAssertEqual(s.draft("task.a", as: TaskInput.self), draft)
        XCTAssertEqual(s.tasks.first, task)
    }
}
