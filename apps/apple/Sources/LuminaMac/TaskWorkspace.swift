import Foundation
import LuminaCore

enum TaskLayout: String, CaseIterable {
    case list = "List"
    case board = "Board"
    case calendar = "Calendar"
}

enum TaskStatus: String, CaseIterable {
    case todo = "To do"
    case progress = "In progress"
    case done = "Done"
    var icon: String {
        switch self {
        case .todo: "circle"
        case .progress: "circle.lefthalf.filled"
        case .done: "checkmark.circle.fill"
        }
    }
    var tone: String {
        switch self {
        case .todo: "muted"
        case .progress: "iris"
        case .done: "accent"
        }
    }
}

extension PlannerTask {
    var status: TaskStatus { completed ? .done : in_progress == true ? .progress : .todo }
    var effectiveDay: String? { [scheduled_on, due_on].compactMap { $0 }.min() }
    var priorityRank: Int { priority == 0 ? 5 : priority }
}

extension TaskInput {
    var status: TaskStatus {
        get { completed ? .done : in_progress == true ? .progress : .todo }
        set {
            completed = newValue == .done
            in_progress = newValue == .progress
        }
    }
    var pastDeadline: Bool {
        guard let scheduled_on, let due_on else { return false }
        return scheduled_on > due_on
    }
    static func capture(_ title: String = "", project: String? = nil, day: String? = nil) -> Self {
        .init(
            completed: false, in_progress: false, labels: [], notes: "", priority: 0,
            project_id: project, recurrence: "none", scheduled_on: day, title: title)
    }
}

enum TaskScope: Hashable {
    case all, personal
    case project(String)
    var id: String? {
        if case .project(let id) = self { return id }
        return nil
    }
}

enum Assignment: Hashable {
    case all, me, unassigned
    case member(String)
}
enum TaskFilter: String, CaseIterable {
    case open = "All open"
    case todo = "To do"
    case progress = "In progress"
    case done = "Done"
    case all = "All including completed"
}
enum DateFilter: String, CaseIterable {
    case all = "All"
    case overdue = "Overdue"
    case today = "Today"
    case tomorrow = "Tomorrow"
    case upcoming = "Upcoming"
    case undated = "No date"
    case range = "Custom range"
}
enum TaskSort: String, CaseIterable {
    case date = "Date"
    case deadline = "Deadline"
    case priority = "Priority"
    case title = "Title A–Z"
    case newest = "Newest first"
}
enum TaskGrouping: String, CaseIterable {
    case date = "Date"
    case project = "Project"
    case status = "Status"
    case priority = "Priority"
    case assignee = "Assignee"
    case none = "None"
}

struct TaskFilters: Equatable {
    var status = TaskFilter.open
    var date = DateFilter.all
    var start: String?
    var end: String?
    var priority: Int?
    var assignment = Assignment.all
    var labels = Set<String>()
    var showCompleted: Bool {
        get { status == .done || status == .all }
        set { status = newValue ? .all : .open }
    }
    var count: Int {
        [status != .open, date != .all, priority != nil, assignment != .all, !labels.isEmpty].filter { $0 }
            .count
    }

    func matches(_ t: PlannerTask, today: String, tomorrow: String, user: String?) -> Bool {
        switch status {
        case .open: if t.completed { return false }
        case .todo: if t.status != .todo { return false }
        case .progress: if t.status != .progress { return false }
        case .done: if !t.completed { return false }
        case .all: break
        }
        switch assignment {
        case .all: break
        case .me: if user == nil || t.assignee_id != user { return false }
        case .unassigned: if t.assignee_id != nil { return false }
        case .member(let id): if t.assignee_id != id { return false }
        }
        if let priority, t.priority != priority { return false }
        if !labels.isEmpty && labels.isDisjoint(with: t.labels) { return false }
        let day = t.effectiveDay
        switch date {
        case .all: return true
        case .today: return day == today
        case .tomorrow: return day == tomorrow
        case .overdue: return day.map { $0 < today } ?? false
        case .upcoming: return day.map { $0 > today } ?? false
        case .undated: return day == nil
        case .range: return day.map { $0 >= (start ?? today) && $0 <= (end ?? today) } ?? false
        }
    }
}

struct TaskGroup: Identifiable {
    let id: String
    let name: String
    let tasks: [PlannerTask]
}

struct TaskWorkspace {
    var layout = TaskLayout.list
    var scope = TaskScope.all
    var search = ""
    var filters = TaskFilters()
    var sort = TaskSort.date
    var grouping = TaskGrouping.date
    var collapsed = Set<String>()
    var daily = false
    var week = false
    var anchor: Date?
    var drawer = false

    func results(_ tasks: [PlannerTask], today: String, tomorrow: String, user: String?) -> [PlannerTask] {
        let query = search.trimmingCharacters(in: .whitespacesAndNewlines).lowercased()
        let filtered = tasks.filter { t in
            if scope != .all && t.project_id != scope.id { return false }
            guard filters.matches(t, today: today, tomorrow: tomorrow, user: user) else { return false }
            return query.isEmpty
                || ([t.title, t.notes] + t.labels).contains { $0.lowercased().contains(query) }
        }
        let created =
            sort == .newest
            ? filtered.reduce(into: [String: Date]()) {
                $0[$1.id] = instant($1.created_at)
            } : [:]
        return filtered.sorted { a, b in
            switch sort {
            case .date:
                if a.effectiveDay != b.effectiveDay { return (a.effectiveDay ?? "~") < (b.effectiveDay ?? "~") }
            case .deadline:
                if a.due_on != b.due_on { return (a.due_on ?? "~") < (b.due_on ?? "~") }
            case .priority:
                if a.priorityRank != b.priorityRank { return a.priorityRank < b.priorityRank }
            case .newest:
                if created[a.id] != created[b.id] {
                    return (created[a.id] ?? .distantPast) > (created[b.id] ?? .distantPast)
                }
            case .title: break
            }
            return (a.title.lowercased(), a.id) < (b.title.lowercased(), b.id)
        }
    }

    func groups(_ tasks: [PlannerTask], today: String, projects: [Project], members: [Person]) -> [TaskGroup] {
        func bucket(_ t: PlannerTask) -> (String, String) {
            switch grouping {
            case .date:
                guard let d = t.effectiveDay else { return ("3", "No date") }
                return d < today ? ("0", "Overdue") : d == today ? ("1", "Today") : ("2", "Upcoming")
            case .status:
                return ("\(TaskStatus.allCases.firstIndex(of: t.status) ?? 0)", t.status.rawValue)
            case .priority: return ("\(t.priorityRank)", TaskPriority(rawValue: t.priority)?.label ?? "None")
            case .project:
                return (t.project_id ?? "", projects.first { $0.id == t.project_id }?.name ?? "Personal")
            case .assignee:
                return (t.assignee_id ?? "", members.first { $0.id == t.assignee_id }?.name ?? "Unassigned")
            case .none: return ("", "All tasks")
            }
        }
        let buckets = Dictionary(grouping: tasks) { bucket($0).0 }
        return buckets.compactMap { key, items -> TaskGroup? in
            guard let first = items.first else { return nil }
            return TaskGroup(id: grouping.rawValue + "." + key, name: bucket(first).1, tasks: items)
        }.sorted {
            if grouping == .project || grouping == .assignee {
                return ($0.name.lowercased(), $0.id) < ($1.name.lowercased(), $1.id)
            }
            return $0.id < $1.id
        }
    }

    func bulkCandidates(_ groups: [TaskGroup]) -> [PlannerTask] {
        guard layout == .list else { return [] }
        return groups.filter { !collapsed.contains($0.id) }.flatMap(\.tasks).filter { !$0.completed }
    }

    func calendarDays(_ cal: Calendar, now: Date) -> [Date] {
        let focus = anchor ?? now
        guard let interval = cal.dateInterval(of: week ? .weekOfYear : .month, for: focus),
            let start = cal.dateInterval(of: .weekOfYear, for: interval.start)?.start
        else { return [] }
        let days = cal.dateComponents([.day], from: start, to: interval.end).day ?? 7
        return (0..<((days + 6) / 7 * 7)).compactMap { cal.date(byAdding: .day, value: $0, to: start) }
    }
}

struct TaskSeed: Identifiable {
    var key: String
    var input: TaskInput
    var id: String { key }
    var recovered = false

    init(_ input: TaskInput, key: String? = nil) {
        self.input = input
        self.key = key ?? "capture.\(input.project_id ?? "personal").\(UUID())"
        recovered = key != nil
    }
}

extension Store {
    var calendar: Calendar {
        var cal = Calendar(identifier: .gregorian)
        cal.timeZone = zone
        cal.firstWeekday = (user?.week_start ?? 1) + 1
        return cal
    }
    var tomorrow: String { dayString(calendar.date(byAdding: .day, value: 1, to: now) ?? now) }
    func displayDay(_ day: String) -> String {
        let parts = day.split(separator: "-").compactMap { Int($0) }
        let cal = calendar
        guard parts.count == 3, let date = cal.date(from: .init(year: parts[0], month: parts[1], day: parts[2]))
        else { return day }
        var style = Date.FormatStyle(timeZone: zone).month(.abbreviated).day()
        if parts[0] != cal.component(.year, from: now) { style = style.year() }
        return date.formatted(style)
    }

    var visible: [PlannerTask] {
        workspace.results(tasks, today: today, tomorrow: tomorrow, user: user?.id)
    }
    var todayCount: Int {
        let day = today
        return tasks.filter { !$0.completed && ($0.effectiveDay.map { $0 <= day } ?? false) }.count
    }
    var members: [Person] {
        var seen = Set<String>()
        return projects.flatMap(\.members).filter { seen.insert($0.id).inserted }.sorted { $0.name < $1.name }
    }
    func showProject(_ project: Project) {
        projects.removeAll { $0.id == project.id }
        projects.append(project)
        workspace.scope = .project(project.id)
        navigate("Tasks")
    }
    func canAccess(_ id: String?) -> Bool {
        id == nil || projects.contains { $0.id == id }
    }
    func inlineTitle(project: String?) -> String {
        _ = draftRevision
        return draft("inline." + (project ?? "personal"), as: String.self) ?? ""
    }
    func setInlineTitle(_ title: String, project: String?) {
        saveDraft("inline." + (project ?? "personal"), title.isEmpty ? nil : title)
    }
    func reconcileScope() {
        if !canAccess(workspace.scope.id) { workspace.scope = .all }
        if case .member(let id) = workspace.filters.assignment, !members.contains(where: { $0.id == id }) {
            workspace.filters.assignment = .all
        }
        if case .project(let p) = panel, !canAccess(p?.id) { panel = nil }
        tasks.removeAll { !canAccess($0.project_id) }
    }
    func newTask(day: String? = nil) {
        let scope = workspace.scope.id
        guard canAccess(scope) else {
            error = "That project is no longer available."
            return
        }
        panel = .task(nil, seed: TaskSeed(.capture(project: scope, day: day)))
    }

    var recoverable: [TaskSeed] {
        _ = draftRevision
        guard let id = user?.id, let data = UserDefaults.standard.dictionary(forKey: "drafts." + id) else {
            return []
        }
        return data.keys.sorted().compactMap { key in
            guard key.hasPrefix("quick.") || key.hasPrefix("task.new.") || key.hasPrefix("capture.") else {
                return nil
            }
            guard let stored = data[key] as? Data else { return nil }
            if let input = try? JSONDecoder().decode(TaskInput.self, from: stored) {
                return TaskSeed(input, key: key)
            }
            guard key.hasPrefix("quick."), let title = try? JSONDecoder().decode(String.self, from: stored),
                !title.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
            else { return nil }
            let page = String(key.dropFirst("quick.".count))
            let personal = ["Today", "Inbox", "Upcoming"].contains(page)
            let day = page == "Today" ? today : page == "Upcoming" ? tomorrow : nil
            return TaskSeed(.capture(title, project: personal ? nil : page, day: day), key: key)
        }
    }

    func acceptTask(_ task: PlannerTask) {
        guard canAccess(task.project_id) else { return }
        if let index = tasks.firstIndex(where: { $0.id == task.id }) {
            if tasks[index].version <= task.version { tasks[index] = task }
        } else {
            tasks.append(task)
        }
    }

    func move(_ task: PlannerTask, to status: TaskStatus) {
        guard task.status != status else { return }
        var input = task.input
        input.status = status
        update(task, input)
    }
    func schedule(_ task: PlannerTask, on day: String) {
        var input = task.input
        input.scheduled_on = day
        if input.pastDeadline {
            var proposal = draft("task." + task.id, as: TaskInput.self) ?? input
            proposal.scheduled_on = day
            panel = .task(task, seed: TaskSeed(proposal))
            error = "That day is past the deadline. Adjust the schedule or due date before saving."
        } else if input != task.input {
            update(task, input)
        }
    }
    private func update(_ task: PlannerTask, _ input: TaskInput) {
        guard canAccess(task.project_id), tasks.contains(task) else {
            error = "This task changed. Review the latest version and try again."
            return
        }
        if var draft = draft("task." + task.id, as: TaskInput.self) {
            // Preserve unsaved edits and make the user review the combined change.
            if input.scheduled_on != task.scheduled_on {
                draft.scheduled_on = input.scheduled_on
            } else {
                draft.status = input.status
            }
            panel = .task(task, seed: TaskSeed(draft))
            notice = "Review your unsaved changes before saving."
            return
        }
        perform {
            let generation = self.epoch
            let saved = try await self.api.editTask(id: task.id, input)
            guard generation == self.epoch, self.tasks.contains(where: { $0.id == task.id }) else { return }
            self.acceptTask(saved)
        }
    }
}
