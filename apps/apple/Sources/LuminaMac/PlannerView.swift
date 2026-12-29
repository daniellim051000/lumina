import LuminaCore
import SwiftUI

enum TaskPriority: Int, CaseIterable {
    case urgent = 1
    case high, medium, low

    var label: String {
        switch self {
        case .urgent: return "Urgent"
        case .high: return "High"
        case .medium: return "Medium"
        case .low: return "Low"
        }
    }
    var tone: String {
        switch self {
        case .urgent: return "coral"
        case .high: return "amber"
        case .medium: return "iris"
        case .low: return "muted"
        }
    }
}

struct TaskList: View {
    @Environment(Store.self) var s
    @Environment(\.accessibilityReduceMotion) var reduce
    @State var title = ""
    @FocusState var captureFocused: Bool
    @State var selecting = false
    @State var selected: Set<String> = []
    @State var showDone = false
    @State var searching = false
    @State var hovered: String?
    @FocusState var searchFocused: Bool
    var body: some View {
        @Bindable var s = s
        VStack(alignment: .leading, spacing: 16) {
            HStack {
                Text(s.page == "Upcoming" ? "Coming up" : "Your tasks").font(.title2.weight(.semibold))
                Spacer()
                Button {
                    searching.toggle()
                    if !searching { s.search = "" }
                } label: {
                    Image(systemName: "magnifyingglass")
                }.help("Search tasks").accessibilityLabel("Search tasks").keyboardShortcut("f")
                Button(selecting ? "Done" : "Select") {
                    selecting.toggle()
                    selected = []
                }
            }.buttonStyle(.borderless)
            if searching {
                TextField("Search titles, notes, labels", text: $s.search).focused($searchFocused).onAppear {
                    searchFocused = true
                }.onExitCommand {
                    searching = false
                    s.search = ""
                }
            }
            if selecting {
                Button("Complete selected (\(selected.count))") {
                    s.perform {
                        _ = try await s.api.bulkTasks(
                            .init(
                                completed: true,
                                tasks: s.tasks.filter { selected.contains($0.id) && !$0.completed }.map {
                                    .init(id: $0.id, version: $0.version)
                                }))
                        selecting = false
                        selected = []
                    }
                }.disabled(selected.isEmpty || s.busy)
            }
            let all = s.visible
            let open = all.filter { !$0.completed }
            let done = all.filter(\.completed)
            if open.isEmpty {
                Text(all.isEmpty && !s.search.isEmpty ? "No matching tasks." : "Nothing on your list.").font(
                    .system(size: 20, design: .serif)
                ).foregroundStyle(Color.tone("muted")).padding(.vertical, 20)
            }
            let priorities = open.filter { (1...2).contains($0.priority) }
            if s.page == "Upcoming" && s.search.isEmpty {
                let dates = Dictionary(grouping: open) { task in
                    [task.scheduled_on, task.due_on].compactMap { $0 }.filter { $0 > s.today }.min() ?? ""
                }
                ForEach(dates.keys.sorted(), id: \.self) { date in group(date, dates[date] ?? []) }
            } else {
                group("Priority", priorities)
                group("To do", open.filter { !(1...2).contains($0.priority) })
            }
            HStack {
                Image(systemName: "plus").foregroundStyle(Color.tone("accent"))
                TextField(s.page == "Upcoming" ? "Add a task for tomorrow…" : "Add a task…", text: $title)
                    .textFieldStyle(.plain).focused($captureFocused).onSubmit(add)
                Button {
                    add()
                } label: {
                    Image(systemName: "return")
                }.buttonStyle(.plain).accessibilityLabel("Add task").disabled(title.isEmpty || s.busy)
            }.padding(12).background(Color.tone("surface"), in: RoundedRectangle(cornerRadius: 8)).overlay(
                RoundedRectangle(cornerRadius: 8).stroke(
                    Color.tone(captureFocused ? "accent" : "line"), lineWidth: captureFocused ? 1.5 : 1
                ).allowsHitTesting(false))
            if !done.isEmpty {
                DisclosureGroup(isExpanded: $showDone) {
                    VStack(spacing: 0) {
                        ForEach(done) { task in
                            row(task)
                            Divider()
                        }
                    }.padding(.top, 6)
                } label: {
                    HStack(spacing: 8) {
                        Text("Completed")
                        Text("\(done.count)").monospacedDigit().font(.caption)
                    }.padding(.leading, 4).padding(.vertical, 4)
                }.foregroundStyle(Color.tone("muted"))
            }
        }.animation(reduce ? nil : .easeInOut(duration: 0.18), value: s.visible.map(\.completed))
            .onChange(of: title) { s.saveDraft("quick." + s.page, title) }
            .task(id: s.page) {
                title = s.draft("quick." + s.page, as: String.self) ?? ""
                selected = []
                selecting = false
            }
    }
    @ViewBuilder func group(_ name: String, _ items: [PlannerTask]) -> some View {
        if !items.isEmpty {
            VStack(alignment: .leading, spacing: 0) {
                HStack {
                    Kicker(name)
                    Text("\(items.count)").font(.caption2.monospacedDigit()).foregroundStyle(Color.tone("muted"))
                }.padding(.bottom, 5)
                ForEach(items) {
                    row($0)
                    Divider()
                }
            }
        }
    }
    func row(_ task: PlannerTask) -> some View {
        HStack(alignment: .center, spacing: 12) {
            Button {
                if selecting {
                    if selected.contains(task.id) { selected.remove(task.id) } else { selected.insert(task.id) }
                } else {
                    s.perform {
                        var input = task.input
                        input.completed.toggle()
                        _ = try await s.api.editTask(id: task.id, input)
                    }
                }
            } label: {
                Image(
                    systemName: selecting
                        ? (selected.contains(task.id) ? "checkmark.square.fill" : "square")
                        : task.completed ? "checkmark.circle.fill" : "circle"
                ).font(.system(size: 21, weight: .light)).foregroundStyle(
                    Color.tone(task.completed ? "accent" : "muted"))
            }.buttonStyle(.plain).accessibilityLabel("Toggle \(task.title)").disabled(
                s.busy || (selecting && task.completed))
            Button {
                s.panel = .task(task)
            } label: {
                VStack(alignment: .leading, spacing: 5) {
                    Text(task.title).font(.system(size: 15, weight: .medium)).strikethrough(task.completed)
                        .lineLimit(2)
                    HStack(spacing: 7) {
                        if let project = s.projects.first(where: { $0.id == task.project_id }) {
                            Circle().fill(Color(hex: project.color)).frame(width: 6, height: 6)
                            Text(project.name)
                        }
                        if task.project_id == nil {
                            Image(systemName: "person")
                            Text("Personal")
                        }
                        if let label = task.labels.first {
                            Text("·")
                            Text(label)
                        }
                        if let date = task.due_on ?? task.scheduled_on, date != s.today || s.page != "Today" {
                            Text(date).foregroundStyle(
                                Color.tone(date < s.today && !task.completed ? "coral" : "muted"))
                        }
                        if task.recurrence != "none" {
                            Image(systemName: "repeat").accessibilityLabel(task.recurrence)
                        }
                        if task.parent_id != nil {
                            Image(systemName: "arrow.turn.down.right").accessibilityLabel("Subtask")
                        }
                    }.font(.caption).foregroundStyle(Color.tone("muted"))
                }.frame(maxWidth: .infinity, alignment: .leading).contentShape(Rectangle())
            }.buttonStyle(.plain)
            if !task.completed, let priority = TaskPriority(rawValue: task.priority) {
                ViewThatFits(in: .horizontal) {
                    Label(priority.label, systemImage: "flag").fixedSize()
                    Image(systemName: "flag")
                }
                .foregroundStyle(Color.tone(priority.tone)).font(.caption.weight(.medium))
                .accessibilityElement(children: .ignore).accessibilityLabel(priority.label + " priority")
                .help(priority.label + " priority")
            }
        }.padding(.vertical, 11)
            .background(hovered == task.id ? Color.tone("sidebar") : .clear, in: RoundedRectangle(cornerRadius: 6))
            .onHover { hovered = $0 ? task.id : nil }
            .contextMenu {
                Button("Edit task…") { s.panel = .task(task) }
                if !task.completed {
                    Button("Link to focus") {
                        s.focusTask = task.id
                        s.focusKind = "work"
                        s.navigate("Focus")
                    }.disabled(s.live != nil)
                }
            }
    }
    func add() {
        let text = title.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !text.isEmpty else { return }
        let page = s.page
        let input = TaskInput(
            completed: false, labels: [], notes: "", priority: 0, project_id: s.project?.id, recurrence: "none",
            scheduled_on: s.captureDay, title: text)
        s.perform {
            _ = try await s.api.addTask(input)
            if page == s.page && title.trimmingCharacters(in: .whitespacesAndNewlines) == text { title = "" }
            if s.draft("quick." + page, as: String.self)?.trimmingCharacters(in: .whitespacesAndNewlines) == text {
                s.saveDraft("quick." + page, Optional<String>.none)
            }
        }
    }
}
struct Rail: View {
    @Environment(Store.self) var s
    var body: some View {
        VStack(alignment: .leading, spacing: 24) {
            FocusCard()
            let completed = s.days.first { $0.date == s.today }?.completed ?? 0
            let remaining = s.todayCount
            HStack {
                Kicker("Daily progress")
                Spacer()
                Text("\(completed) of \(completed+remaining)").font(.caption.monospacedDigit())
            }
            GeometryReader { g in
                Capsule().fill(Color.tone("line")).overlay(alignment: .leading) {
                    Capsule().fill(Color.tone("accent")).frame(
                        width: g.size.width * CGFloat(completed) / CGFloat(max(1, completed + remaining)))
                }
            }.frame(height: 6).padding(.top, -12)
            Divider()
            MoodPicker()
        }
    }
}
struct FocusCard: View {
    @Environment(Store.self) var s
    @Environment(\.accessibilityReduceMotion) var reduce
    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            Coast().frame(height: 174)
            VStack(alignment: .leading, spacing: 9) {
                HStack {
                    Image(systemName: "waveform")
                    Kicker("Focus companion")
                    Spacer()
                    if s.live != nil {
                        Image(systemName: "circle.fill").font(.system(size: 7)).foregroundStyle(
                            Color.tone("accent"))
                    }
                }
                TimelineView(.periodic(from: .now, by: 1)) { t in
                    Text(clock(s.remaining(t.date))).font(.system(size: 49, weight: .light)).tracking(-2)
                        .monospacedDigit().contentTransition(reduce ? .identity : .numericText(countsDown: true))
                        .animation(reduce ? nil : .easeOut(duration: 0.22), value: s.remaining(t.date))
                }
                let link = s.tasks.first { $0.id == (s.live?.task_id ?? s.focusTask) }
                if s.live == nil && s.page == "Today" {
                    Menu {
                        Button("Unlinked") { s.focusTask = nil }
                        ForEach(s.tasks.filter { !$0.completed }) { task in
                            Button(task.title) { s.focusTask = task.id }
                        }
                        Divider()
                        Button("Session settings…") { s.navigate("Focus") }
                    } label: {
                        Label(link?.title ?? "Link a task", systemImage: "link").lineLimit(1)
                    }.menuStyle(.borderlessButton).fixedSize(horizontal: false, vertical: true).foregroundStyle(
                        Color.tone("muted"))
                } else {
                    Text(link?.title ?? s.preset?.name ?? "Focus interval")
                        .font(.callout).foregroundStyle(Color.tone("muted")).lineLimit(2)
                }
                Button {
                    s.timer(s.live?.status == "paused" ? "resume" : "pause")
                } label: {
                    Label(
                        s.live == nil
                            ? (s.focusKind == "work" ? "Start focus" : "Start break")
                            : s.live?.status == "paused" ? "Resume focus" : "Pause focus",
                        systemImage: s.live?.status == "active" ? "pause.fill" : "play.fill"
                    ).frame(maxWidth: .infinity)
                }.buttonStyle(Primary()).disabled(s.focus == nil || s.busy).padding(.top, 5)
            }.padding(19)
        }.background(Color.tone("surface")).clipShape(RoundedRectangle(cornerRadius: 12)).overlay(
            RoundedRectangle(cornerRadius: 12).stroke(Color.tone("line")))
    }
}
struct MoodPicker: View {
    @Environment(Store.self) var s
    var body: some View {
        let current = s.days.first { $0.date == s.today }?.mood
        VStack(alignment: .leading, spacing: 12) {
            Kicker("Daily check-in")
            Text("How are you feeling?").font(.system(size: 19, design: .serif))
            HStack(spacing: 3) {
                ForEach(1...10, id: \.self) { score in
                    Button {
                        s.perform { _ = try await s.api.setMood(.init(date: s.today, score: score)) }
                    } label: {
                        Text("\(score)").font(.system(size: 11, weight: .medium)).frame(
                            maxWidth: .infinity, minHeight: 26
                        ).foregroundStyle(Color.tone(score == current ? "on_accent" : "muted")).background(
                            Color.tone(score == current ? "accent" : "sidebar"),
                            in: RoundedRectangle(cornerRadius: 5))
                    }.buttonStyle(.plain).accessibilityLabel("Mood \(score) out of ten").accessibilityAddTraits(
                        current == score ? .isSelected : []
                    ).disabled(s.busy)
                }
            }
            HStack {
                Text("Low")
                Spacer()
                Text("High")
            }.font(.caption2).foregroundStyle(Color.tone("muted"))
        }
    }
}
