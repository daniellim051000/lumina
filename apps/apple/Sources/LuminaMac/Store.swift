import LuminaCore
import SwiftUI
import UserNotifications

enum Panel: Identifiable {
    case task(PlannerTask?, seed: TaskSeed? = nil)
    case account
    case project(Project?)
    case presets, invites, verify
    var id: String {
        switch self {
        case .task(let t, let seed): return "task" + (t?.id ?? seed?.key ?? "")
        case .project(let p): return "project" + (p?.id ?? "")
        case .account: return "account"
        case .presets: return "presets"
        case .invites: return "invites"
        case .verify: return "verify"
        }
    }
}

@MainActor @Observable final class Store {
    var api = API() {
        didSet {
            guard started, api.token != oldValue.token || api.base != oldValue.base else { return }
            stopSession()
            if oldValue.token != nil { resetWorkspace() }
            if api.token != nil { beginSession() }
        }
    }
    var user: Profile?
    var tasks: [PlannerTask] = []
    var projects: [Project] = []
    var days: [DaySummary] = []
    var journal = JournalBook()
    var history: [FocusSession] = []
    var focus: Focus?
    var page = "Tasks"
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
    var workspace = TaskWorkspace()
    var dayTick = Date()
    var draftRevision = 0
    var dragSession = UUID()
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
    @ObservationIgnored private var started = false
    @ObservationIgnored private var temporarySession = false
    @ObservationIgnored private var events: Task<Void, Never>?
    @ObservationIgnored private var fallback: Task<Void, Never>?
    @ObservationIgnored private var menuTicker: Task<Void, Never>?
    private(set) var menuSeconds: Int?
    @ObservationIgnored private var debounce: Task<Void, Never>?
    @ObservationIgnored private var snapshot: Task<Void, Never>?
    @ObservationIgnored private var refreshAgain = false
    @ObservationIgnored private var burstStart: ContinuousClock.Instant?
    private(set) var lastEvent: ContinuousClock.Instant?
    private(set) var revision = 0

    deinit {
        menuTicker?.cancel()
        events?.cancel()
        fallback?.cancel()
        debounce?.cancel()
        snapshot?.cancel()
    }

    func startSync(
        credentialTimeout: Duration = .seconds(3),
        readCredential: @escaping @Sendable (URL) -> String? = { Credential(base: $0).read() }
    ) {
        guard !started else { return }
        started = true
        if api.token != nil {
            beginSession()
            return
        }
        let base = api.base
        let generation = epoch
        // The system keychain may wait on the signing identity of an older build.
        // A detached security call can't be cancelled. Ignore its result on timeout.
        let deadline = Task { [weak self] in
            try? await Task.sleep(for: credentialTimeout)
            guard let self, !Task.isCancelled, started, epoch == generation,
                api.base == base, api.token == nil else { return }
            epoch += 1
            loading = false
            #if DEBUG
                if base.scheme == "http" {
                    temporarySession = true
                    notice = "Keychain didn’t respond. Sign in for this local session only."
                    return
                }
            #endif
            notice = "Session restoration timed out. Sign in again."
        }
        Task { [weak self] in
            let token = await Task.detached { readCredential(base) }.value
            deadline.cancel()
            guard let self, started, epoch == generation, api.base == base, api.token == nil else { return }
            if let token {
                api.token = token  // The API observer starts synchronization.
            } else {
                loading = false
            }
        }
    }

    private func beginSession() {
        let generation = epoch
        let service = api
        // The initial server event normally lands within this debounce window.
        requestRefresh()
        let receive: @Sendable () async -> Void = { [weak self] in
            await self?.receivedEvent(generation)
        }
        events = Task { [weak self] in
            var delay = 1
            while !Task.isCancelled {
                do {
                    try await service.updates(onRefresh: receive)
                } catch let problem as ServiceError where problem.status == 401 {
                    guard !Task.isCancelled, self?.epoch == generation else { return }
                    self?.handle(problem)
                    return
                } catch {
                    if Task.isCancelled { return }
                }
                guard !Task.isCancelled, self?.epoch == generation else { return }
                if self?.lastEvent != nil { delay = 1 }
                self?.lastEvent = nil
                try? await Task.sleep(for: .seconds(delay))
                delay = min(delay * 2, 8)
            }
        }
        fallback = Task { [weak self] in
            while !Task.isCancelled {
                try? await Task.sleep(for: .seconds(6))
                guard let self, !Task.isCancelled, epoch == generation else { return }
                let changedDay = dayString(dayTick) != dayString(now)
                if changedDay { dayTick = now }
                let stale = lastEvent.map { $0.duration(to: .now) > .seconds(35) } ?? true
                if (changedDay || stale || !syncError.isEmpty) && snapshot == nil && debounce == nil && !busy {
                    requestRefresh()
                }
            }
        }
    }

    private func receivedEvent(_ generation: Int) {
        guard generation == epoch, !Task.isCancelled else { return }
        lastEvent = .now
        requestRefresh()
    }

    private func requestRefresh() {
        let generation = epoch
        if let burstStart, burstStart.duration(to: .now) >= .milliseconds(650) { return }
        if burstStart == nil { burstStart = .now }
        debounce?.cancel()
        debounce = Task { [weak self] in
            try? await Task.sleep(for: .milliseconds(200))
            guard let self, !Task.isCancelled, epoch == generation else { return }
            debounce = nil
            burstStart = nil
            // A successful write already requests a fresh snapshot.
            if !busy { await refresh() } else { refreshAgain = true }
        }
    }

    func stopSync() {
        started = false
        stopSession()
    }

    private func stopSession() {
        epoch += 1
        menuTicker?.cancel()
        menuTicker = nil
        menuSeconds = nil
        events?.cancel()
        fallback?.cancel()
        debounce?.cancel()
        snapshot?.cancel()
        events = nil
        fallback = nil
        debounce = nil
        snapshot = nil
        lastEvent = nil
        burstStart = nil
        refreshAgain = false
    }
    var now: Date { Date() }
    var zone: TimeZone { TimeZone(identifier: user?.timezone ?? "") ?? .current }
    var today: String {
        _ = dayTick
        return dayString(now)
    }
    func dayString(_ date: Date) -> String {
        let f = DateFormatter()
        f.locale = Locale(identifier: "en_US_POSIX")
        f.timeZone = zone
        f.dateFormat = "yyyy-MM-dd"
        return f.string(from: date)
    }
    var project: Project? { projects.first { $0.id == workspace.scope.id } }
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
        // A TimelineView inside MenuBarExtra can repeatedly invalidate the AppKit
        // status item even when a paused timer's label never changes.
        menuTicker?.cancel()
        menuTicker = nil
        menuSeconds = live == nil ? nil : remaining(.now)
        if live?.status == "active" {
            menuTicker = Task { [weak self] in
                while !Task.isCancelled {
                    try? await Task.sleep(for: .seconds(1))
                    guard !Task.isCancelled, let self, live?.status == "active" else { return }
                    let seconds = remaining(.now)
                    if menuSeconds != seconds { menuSeconds = seconds }
                    if seconds <= 0 { return }
                }
            }
        }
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
        let base = api.base
        do {
            if !temporarySession {
                try await Task.detached { try Credential(base: base).save(token) }.value
            }
        } catch {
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
        if initial { journal.connect(self) }
        UserDefaults.standard.set(profile.id, forKey: "signedInID")
        if !previewingTheme { saveTheme(profile.theme) }
        if initial && !profile.onboarded { panel = .account }
    }
    func clear() {
        if !temporarySession { Credential(base: api.base).clear() }
        if !started {
            stopSession()
            resetWorkspace()
        }
        api.token = nil
    }
    private func resetWorkspace() {
        if let id = user?.id ?? UserDefaults.standard.string(forKey: "signedInID") {
            journal.clear(id)
            UserDefaults.standard.removeObject(forKey: "drafts." + id)
        }
        UserDefaults.standard.removeObject(forKey: "signedInID")
        avatar = nil
        avatarPath = nil
        reminders = [:]
        alertsEnabled = false
        user = nil
        loading = false
        previewingTheme = false
        focusKind = "work"
        invitesLeft = 0
        tasks = []
        projects = []
        days = []
        journal = JournalBook()
        history = []
        focus = nil
        focusTask = nil
        pendingStart = nil
        panel = nil
        page = "Tasks"
        auth = "Sign in"
        pendingInvitation = ""
        code = ""
        error = ""
        syncError = ""
        notice = ""
        workspace = TaskWorkspace()
        dragSession = UUID()
        loaded = false
        if Bundle.main.bundleURL.pathExtension == "app" {
            UNUserNotificationCenter.current().removeAllPendingNotificationRequests()
        }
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
        let generation = epoch
        Task {
            defer { busy = false }
            guard epoch == generation else { return }
            do {
                try await work()
                if epoch == generation { await refresh() }
            } catch {
                guard epoch == generation else { return }
                if case .account = panel, (error as? ServiceError)?.status == 401 {
                    // Account confirmation and expired devices can both return 401.
                    do {
                        _ = try await api.profile()
                        guard epoch == generation else { return }
                        self.error = "Check your current password and try again."
                    } catch {
                        guard epoch == generation else { return }
                        handle(error)
                    }
                } else {
                    handle(error)
                }
                let status = (error as? ServiceError)?.status ?? 0
                if (refreshAgain || [403, 404, 409].contains(status)) && api.token != nil {
                    await refresh()
                }
            }
        }
    }
    func refresh() async {
        guard api.token != nil else { return }
        debounce?.cancel()
        debounce = nil
        burstStart = nil
        if let snapshot {
            refreshAgain = true
            await snapshot.value
            return
        }
        let generation = epoch
        let job = Task { [weak self] in
            guard let self, epoch == generation else { return }
            repeat {
                refreshAgain = false
                await loadSnapshot(generation)
                guard epoch == generation else { return }
                loading = false
            } while refreshAgain && !Task.isCancelled
            snapshot = nil
        }
        snapshot = job
        await job.value
    }

    private func loadSnapshot(_ generation: Int) async {
        let service = api
        do {
            let profile = try await service.profile()
            guard epoch == generation else { return }
            adopt(profile)
            async let p = service.listProjects()
            async let f = service.focus()
            async let d = service.insights()
            async let t = allTasks(service)
            async let h = allHistory(service)
            let (ps, fs, ds, ts, hs) = try await (p, f, d, t, h)
            guard epoch == generation else { return }
            projects = ps.items
            invitesLeft = ps.invites_left
            let previous = live
            apply(fs)
            tasks = ts
            days = ds.days
            history = hs
            reconcileScope()
            if live == nil && !tasks.contains(where: { $0.id == focusTask && !$0.completed }) {
                focusTask = nil
            }
            if let previous,
                live == nil && previous.status == "active"
                    && (instant(previous.ends_at) ?? .distantFuture) <= Date().addingTimeInterval(clockOffset)
            {
                notice = "Your focus interval has ended."
            }
            revision += 1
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
                result = try await self.api.controlFocus(
                    id: live.id, .init(action: action, version: live.version))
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
    func draft<T: Codable>(_ key: String, as: T.Type) -> T? {
        guard let id = user?.id,
            let data = UserDefaults.standard.dictionary(forKey: "drafts." + id)?[key] as? Data
        else { return nil }
        return try? JSONDecoder().decode(T.self, from: data)
    }
    func saveDraft<T: Codable>(_ key: String, _ value: T?) {
        guard let id = user?.id else { return }
        let name = "drafts." + id
        var data = UserDefaults.standard.dictionary(forKey: name) ?? [:]
        data[key] = value.flatMap { try? JSONEncoder().encode($0) }
        UserDefaults.standard.set(data, forKey: name)
        draftRevision += 1
    }
    func navigate(_ name: String) {
        if name != "Journal" { journal.focusMode = false }
        page = name
    }
}
struct ServiceErrorLocal: LocalizedError {
    let text: String
    init(_ text: String) { self.text = text }
    var errorDescription: String? { text }
}
