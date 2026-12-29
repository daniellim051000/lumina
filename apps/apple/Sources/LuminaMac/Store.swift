import LuminaCore
import SwiftUI
import UserNotifications

enum Panel: Identifiable {
    case task(PlannerTask?)
    case account
    case project(Project?)
    case journal(Entry?)
    case presets, invites, verify
    var id: String {
        switch self {
        case .task(let t): return "task" + (t?.id ?? "")
        case .journal(let e): return "entry" + (e?.id ?? "")
        case .project(let p): return "project" + (p?.id ?? "")
        case .account: return "account"
        case .presets: return "presets"
        case .invites: return "invites"
        case .verify: return "verify"
        }
    }
}

@MainActor @Observable final class Store {
    var api = API(
        base: (Bundle.main.object(forInfoDictionaryKey: "LuminaAPI") as? String).flatMap(URL.init(string:)) ?? URL(
            string: "http://localhost:5150/api/v1")!)
    var user: Profile?
    var tasks: [PlannerTask] = []
    var projects: [Project] = []
    var days: [DaySummary] = []
    var entries: [Entry] = []
    var history: [FocusSession] = []
    var focus: Focus?
    var page = "Today"
    var panel: Panel?
    var error = ""
    var syncError = ""
    var notice = ""
    var auth = "Sign in"
    var code = ""
    var pendingInvitation = ""
    var theme = UserDefaults.standard.string(forKey: "appearance") ?? "system"
    var scheme: ColorScheme? { theme == "light" ? .light : theme == "dark" ? .dark : nil }
    var previewingTheme = false
    var loading = true
    var busy = false
    var loaded = false
    var search = ""
    var focusTask: String?
    var focusKind = "work"
    var pendingStart: FocusStart?
    var clockOffset = 0.0
    var epoch = 0
    var invitesLeft = 0
    var avatar: NSImage?
    var avatarPath: String?
    var reminders: [String: Date] = [:]
    var alertsEnabled = false
    var refreshing = false
    private var refreshAgain = false
    @ObservationIgnored private var polling: Task<Void, Never>?
    func startSync() {
        guard polling == nil else { return }
        polling = Task { [weak self] in
            await self?.bootstrap()
            while !Task.isCancelled {
                try? await Task.sleep(for: .seconds(6))
                guard let self else { return }
                if !self.busy { await self.refresh() }
            }
        }
    }
    var now: Date { Date() }
    var zone: TimeZone { TimeZone(identifier: user?.timezone ?? "") ?? .current }
    var today: String { dayString(now) }
    func dayString(_ date: Date) -> String {
        let f = DateFormatter()
        f.locale = Locale(identifier: "en_US_POSIX")
        f.timeZone = zone
        f.dateFormat = "yyyy-MM-dd"
        return f.string(from: date)
    }
    var project: Project? { projects.first { $0.id == page } }
    var live: FocusSession? { focus?.session.flatMap { ["active", "paused"].contains($0.status) ? $0 : nil } }
    var preset: FocusPreset? {
        guard let settings = focus?.settings, settings.presets.indices.contains(settings.selected) else {
            return nil
        }
        return settings.presets[settings.selected]
    }
    func remaining(_ date: Date) -> Int {
        guard let live else {
            switch focusKind {
            case "short_break": return preset?.short_seconds ?? 300
            case "long_break": return preset?.long_seconds ?? 900
            default: return preset?.work_seconds ?? 1500
            }
        }
        guard live.status == "active", let end = instant(live.ends_at) else { return live.remaining_seconds }
        return max(0, Int(ceil(end.timeIntervalSince(date) - clockOffset)))
    }
    func apply(_ state: Focus) {
        if let stamp = instant(state.server_time) { clockOffset = stamp.timeIntervalSinceNow }
        focus = state
        if let live {
            focusKind = live.kind
            focusTask = live.task_id
            pendingStart = nil
        }
    }
    func saveTheme(_ value: String) {
        theme = value
        UserDefaults.standard.set(value, forKey: "appearance")
    }
    func login(_ credentials: Credentials) async throws {
        let login = try await api.deviceLogin(credentials)
        guard let token = login.bearer else { throw ServiceErrorLocal("Missing device credential.") }
        do { try Credential(base: api.base).save(token) } catch {
            var failed = api
            failed.token = token
            _ = try? await failed.logout()
            throw error
        }
        api.token = token
        adopt(login.user)
        code = pendingInvitation
        pendingInvitation = ""
    }
    func adopt(_ profile: Profile) {
        let initial = user == nil
        user = profile
        UserDefaults.standard.set(profile.id, forKey: "signedInID")
        if !previewingTheme { saveTheme(profile.theme) }
        if initial && !profile.onboarded { panel = .account }
    }
    func clear() {
        epoch += 1
        if let id = user?.id ?? UserDefaults.standard.string(forKey: "signedInID") {
            UserDefaults.standard.removeObject(forKey: "drafts." + id)
        }
        UserDefaults.standard.removeObject(forKey: "signedInID")
        avatar = nil
        avatarPath = nil
        reminders = [:]
        alertsEnabled = false
        Credential(base: api.base).clear()
        api.token = nil
        user = nil
        previewingTheme = false
        focusKind = "work"
        invitesLeft = 0
        tasks = []
        projects = []
        days = []
        entries = []
        history = []
        focus = nil
        focusTask = nil
        pendingStart = nil
        panel = nil
        page = "Today"
        auth = "Sign in"
        pendingInvitation = ""
        code = ""
        error = ""
        syncError = ""
        notice = ""
        search = ""
        loaded = false
        if Bundle.main.bundleURL.pathExtension == "app" {
            UNUserNotificationCenter.current().removeAllPendingNotificationRequests()
        }
    }
    func bootstrap() async {
        guard api.token == nil else { return }
        api.token = Credential(base: api.base).read()
        if api.token != nil { await refresh() }
        loading = false
    }
    func handle(_ err: Error) {
        if (err as? ServiceError)?.status == 401 && api.token != nil { clear() }
        error = err.localizedDescription
    }
    func perform(_ work: @escaping @MainActor () async throws -> Void) {
        guard !busy else { return }
        busy = true
        error = ""
        notice = ""
        Task {
            defer { busy = false }
            do {
                try await work()
                await refresh()
            } catch { handle(error) }
        }
    }
    func refresh() async {
        guard api.token != nil else { return }
        guard !refreshing else {
            refreshAgain = true
            return
        }
        refreshing = true
        defer {
            refreshing = false
            if refreshAgain {
                refreshAgain = false
                Task { await refresh() }
            }
        }
        let generation = epoch
        let service = api
        do {
            let profile = try await service.profile()
            guard epoch == generation else { return }
            adopt(profile)
            async let p = service.listProjects()
            async let f = service.focus()
            async let d = service.insights()
            async let t = allTasks(service)
            async let j = allEntries(service)
            async let h = allHistory(service)
            let (ps, fs, ds, ts, js, hs) = try await (p, f, d, t, j, h)
            guard epoch == generation else { return }
            projects = ps.items
            invitesLeft = ps.invites_left
            let previous = live
            apply(fs)
            tasks = ts
            entries = js
            days = ds.days
            history = hs
            if live == nil && !tasks.contains(where: { $0.id == focusTask && !$0.completed }) { focusTask = nil }
            if !sections.contains(where: { $0.0 == page }) && project == nil { navigate("Today") }
            if let previous,
                live == nil && previous.status == "active"
                    && (instant(previous.ends_at) ?? .distantFuture) <= Date().addingTimeInterval(clockOffset)
            {
                notice = "Your focus interval has ended."
            }
            loaded = true
            syncError = ""
            updateAlerts()
            if profile.avatar_url != avatarPath {
                let data = profile.avatar_url == nil ? nil : try? await service.avatar(id: profile.id)
                guard epoch == generation else { return }
                avatar = data.flatMap(NSImage.init(data:))
                avatarPath = profile.avatar_url
            }
        } catch {
            guard epoch == generation else { return }
            if error is CancellationError { return }
            if (error as? ServiceError)?.status == 401 {
                handle(error)
            } else {
                syncError = "Unable to sync. Your open drafts stay on this Mac."
            }
        }
    }
    func allTasks(_ s: API) async throws -> [PlannerTask] {
        var cursor: String?
        var items: [PlannerTask] = []
        repeat {
            let p = try await s.listTasks(cursor: cursor)
            items += p.items
            cursor = p.next_cursor
        } while cursor != nil
        return items
    }
    func allEntries(_ s: API) async throws -> [Entry] {
        var cursor: String?
        var items: [Entry] = []
        repeat {
            let p = try await s.listEntries(cursor: cursor)
            items += p.items
            cursor = p.next_cursor
        } while cursor != nil
        return items
    }
    func allHistory(_ s: API) async throws -> [FocusSession] {
        var cursor: String?
        var items: [FocusSession] = []
        repeat {
            let p = try await s.focusHistory(cursor: cursor)
            items += p.items
            cursor = p.next_cursor
        } while cursor != nil
        return items
    }
    func timer(_ action: String) {
        perform {
            let result: Focus
            if let live = self.live {
                result = try await self.api.controlFocus(id: live.id, .init(action: action, version: live.version))
            } else {
                if self.pendingStart?.task_id != self.focusTask || self.pendingStart?.kind != self.focusKind {
                    self.pendingStart = nil
                }
                let req =
                    self.pendingStart
                    ?? FocusStart(kind: self.focusKind, request_id: UUID().uuidString, task_id: self.focusTask)
                self.pendingStart = req
                result = try await self.api.startFocus(req)
                self.pendingStart = nil
            }
            self.apply(result)
            self.updateAlerts()
        }
    }
    func updateAlerts() {
        let now = Date().addingTimeInterval(clockOffset)
        if reminders.contains(where: { $0.key != "focus" && $0.value <= now }) {
            notice = "A task reminder is due."
        }
        var next: [String: Date] = [:]
        for task in tasks where !task.completed {
            if let due = instant(task.reminder_at), due > now { next["task." + task.id] = due }
        }
        let end = live?.status == "active" ? instant(live?.ends_at) : nil
        if let end, end > now { next["focus"] = end }
        guard Bundle.main.bundleURL.pathExtension == "app" else {
            reminders = next
            return
        }
        let center = UNUserNotificationCenter.current()
        if user?.notifications != true {
            center.removeAllPendingNotificationRequests()
            reminders = next
            alertsEnabled = false
            return
        }
        let stale = reminders.keys.filter { next[$0] == nil }
        center.removePendingNotificationRequests(withIdentifiers: stale)
        for (id, date) in next where reminders[id] != date || !alertsEnabled {
            let content = UNMutableNotificationContent()
            content.title = "Lumina"
            content.body = id == "focus" ? "Your focus interval has ended." : "A task reminder is due."
            let trigger = UNTimeIntervalNotificationTrigger(
                timeInterval: max(1, date.timeIntervalSince(now)), repeats: false)
            center.add(.init(identifier: id, content: content, trigger: trigger)) { _ in }
        }
        alertsEnabled = true
        reminders = next
    }
    var captureDay: String? {
        if page == "Today" { return today }
        guard page == "Upcoming" else { return nil }
        var calendar = Calendar(identifier: .gregorian)
        calendar.timeZone = zone
        return calendar.date(byAdding: .day, value: 1, to: Date()).map(dayString)
    }
    var visible: [PlannerTask] { visibleTasks(in: page, query: search) }
    var todayCount: Int { visibleTasks(in: "Today", query: "").filter { !$0.completed }.count }
    func visibleTasks(in page: String, query search: String) -> [PlannerTask] {
        let today = self.today
        return tasks.filter { t in
            let matches: Bool
            switch page {
            case "Today":
                matches =
                    t.completed
                    ? instant(t.completed_at).map(dayString) == today
                        || (t.completed_at == nil && t.scheduled_on == today)
                    : (t.scheduled_on.map { $0 <= today } ?? false) || (t.due_on.map { $0 <= today } ?? false)
            case "Upcoming": matches = !t.completed && ((t.scheduled_on ?? "") > today || (t.due_on ?? "") > today)
            case "Inbox": matches = t.project_id == nil
            default: matches = t.project_id == page
            }
            return matches
                && (search.isEmpty
                    || ([t.title, t.notes] + t.labels).joined(separator: " ").localizedCaseInsensitiveContains(
                        search))
        }
    }
    func draft<T: Codable>(_ key: String, as: T.Type) -> T? {
        guard let id = user?.id, let data = UserDefaults.standard.dictionary(forKey: "drafts." + id)?[key] as? Data
        else { return nil }
        return try? JSONDecoder().decode(T.self, from: data)
    }
    func saveDraft<T: Codable>(_ key: String, _ value: T?) {
        guard let id = user?.id else { return }
        let name = "drafts." + id
        var data = UserDefaults.standard.dictionary(forKey: name) ?? [:]
        data[key] = value.flatMap { try? JSONEncoder().encode($0) }
        UserDefaults.standard.set(data, forKey: name)
    }
    func navigate(_ name: String) {
        page = name
        search = ""
    }
}
struct ServiceErrorLocal: LocalizedError {
    let text: String
    init(_ text: String) { self.text = text }
    var errorDescription: String? { text }
}
