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
                        .monospacedDigit().contentTransition(
                            reduce ? .identity : .numericText(countsDown: true)
                        )
                        .animation(reduce ? nil : .easeOut(duration: 0.22), value: s.remaining(t.date))
                }
                let link = s.tasks.first { $0.id == (s.live?.task_id ?? s.focusTask) }
                if s.live == nil && s.page == "Tasks" {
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

private struct InlineTask: View {
    @Environment(Store.self) var s
    @FocusState private var focused: Bool
    let project: String?
    var body: some View {
        let destination = s.project?.name ?? "Personal"
        let title = Binding(
            get: { s.inlineTitle(project: project) },
            set: { s.setInlineTitle($0, project: project) })
        let text = title.wrappedValue.trimmingCharacters(in: .whitespacesAndNewlines)
        return HStack(spacing: 10) {
            Image(systemName: "plus").foregroundStyle(Color.tone("accent"))
            TextField("Add a task to \(destination)", text: title)
                .textFieldStyle(.plain).focused($focused).onSubmit { submit(text) }
            if !text.isEmpty {
                Text(destination).font(.caption).lineLimit(1).foregroundStyle(Color.tone("muted"))
                Button { submit(text) } label: {
                    Image(systemName: "return")
                }.buttonStyle(.borderless).accessibilityLabel("Add task").disabled(s.busy)
            }
        }
        .padding(.horizontal, 13).frame(height: 42)
        .background(Color.tone("surface"), in: RoundedRectangle(cornerRadius: 9))
        .overlay(RoundedRectangle(cornerRadius: 9).stroke(Color.tone(focused ? "accent" : "line")))
    }
    private func submit(_ text: String) {
        guard !text.isEmpty, s.canAccess(project), s.workspace.scope.id == project else { return }
        let epoch = s.epoch
        s.perform {
            let task = try await s.api.addTask(.capture(text, project: project))
            guard epoch == s.epoch else { return }
            s.acceptTask(task)
            if s.inlineTitle(project: project).trimmingCharacters(in: .whitespacesAndNewlines) == text {
                s.setInlineTitle("", project: project)
            }
            if !s.visible.contains(where: { $0.id == task.id }) {
                s.notice = "Task added outside the current filters."
            }
        }
    }
}

struct TaskList: View {
    @Environment(Store.self) var s
    let groups: [TaskGroup]
    let selecting: Bool
    @Binding var selected: Set<String>
    @State private var hovered: String?
    var body: some View {
        LazyVStack(alignment: .leading, spacing: 20) {
            if !selecting {
                InlineTask(project: s.workspace.scope.id).id(s.workspace.scope.id)
            }
            if groups.isEmpty {
                ContentUnavailableView(
                    "No matching tasks", systemImage: "checklist",
                    description: Text("Add a task or reset your filters."))
            }
            ForEach(groups) { group in
                let collapsed = s.workspace.collapsed.contains(group.id)
                Section {
                    if !collapsed {
                        ForEach(group.tasks) { task in
                            row(task)
                        }
                    }
                } header: {
                    Button {
                        if collapsed {
                            s.workspace.collapsed.remove(group.id)
                        } else {
                            s.workspace.collapsed.insert(group.id)
                        }
                    } label: {
                        HStack(spacing: 9) {
                            Image(systemName: collapsed ? "chevron.right" : "chevron.down").font(
                                .caption.bold()
                            ).frame(width: 12)
                            Text(group.name).font(.system(size: 14, weight: .semibold))
                            Text("\(group.tasks.count)").monospacedDigit().font(.caption)
                                .padding(.horizontal, 7).padding(.vertical, 2)
                                .background(Color.tone("sidebar"), in: Capsule())
                            Rectangle().fill(Color.tone("line")).frame(height: 1)
                        }.foregroundStyle(Color.tone(group.id == "Date.0" ? "coral" : "muted")).contentShape(
                            Rectangle())
                    }.buttonStyle(.plain).accessibilityValue(collapsed ? "Collapsed" : "Expanded")
                }
            }
        }.frame(maxWidth: .infinity, alignment: .leading)
    }
    func row(_ task: PlannerTask) -> some View {
        HStack(spacing: 12) {
            Button {
                if selecting {
                    if selected.contains(task.id) { selected.remove(task.id) } else { selected.insert(task.id) }
                } else {
                    s.move(task, to: task.completed ? .todo : .done)
                }
            } label: {
                Image(
                    systemName: selecting
                        ? (selected.contains(task.id) ? "checkmark.square.fill" : "square") : task.status.icon
                )
                .font(.system(size: 20, weight: .light)).foregroundStyle(Color.tone(task.status.tone))
            }.buttonStyle(.plain).disabled(s.busy || (selecting && task.completed))
                .accessibilityLabel(
                    (selecting ? "Select " : task.completed ? "Reopen " : "Complete ") + task.title
                )
                .accessibilityValue(
                    selecting
                        ? (selected.contains(task.id) ? "Selected" : "Not selected") : task.status.rawValue)
            TaskDetails(task: task)
            StatusMenu(task: task)
        }.padding(.horizontal, 6).padding(.vertical, 5)
            .background(
                hovered == task.id ? Color.tone("sidebar") : .clear, in: RoundedRectangle(cornerRadius: 7)
            )
            .onHover { hovered = $0 ? task.id : nil }
            .contextMenu { TaskActions(task: task) }
    }
}

struct TaskActions: View {
    @Environment(Store.self) var s
    let task: PlannerTask
    var body: some View {
        Button("Edit task…") { s.panel = .task(task) }
        if !task.completed {
            Button("Link to focus") {
                s.focusTask = task.id
                s.focusKind = "work"
                s.navigate("Focus")
            }.disabled(s.live != nil)
        }
        Divider()
        ForEach(TaskStatus.allCases, id: \.self) { state in
            Button {
                s.move(task, to: state)
            } label: {
                Label("Move to \(state.rawValue)", systemImage: state.icon)
            }.disabled(s.busy || state == task.status)
        }
    }
}

struct StatusMenu: View {
    let task: PlannerTask
    var body: some View {
        Menu {
            TaskActions(task: task)
        } label: {
            Image(systemName: "ellipsis").frame(width: 22, height: 22)
        }.menuStyle(.borderlessButton).menuIndicator(.hidden).fixedSize()
            .accessibilityLabel("Change status or edit \(task.title)").help("Task actions")
    }
}

struct TaskDetails: View {
    @Environment(Store.self) var s
    let task: PlannerTask
    var card = false
    var body: some View {
        Button {
            s.panel = .task(task)
        } label: {
            VStack(alignment: .leading, spacing: card ? 12 : 6) {
                Text(task.title).font(.system(size: 15, weight: .medium)).strikethrough(task.completed)
                    .lineLimit(card ? 4 : 2).multilineTextAlignment(.leading).fixedSize(
                        horizontal: false, vertical: true)
                TaskTags {
                    if let project = s.projects.first(where: { $0.id == task.project_id }) {
                        HStack(spacing: 5) {
                            Circle().fill(Color(hex: project.color)).frame(width: 7, height: 7)
                            Text(project.name)
                        }
                    } else {
                        Label("Personal", systemImage: "person")
                    }
                    if let priority = TaskPriority(rawValue: task.priority) {
                        Label(priority.label, systemImage: "flag.fill").foregroundStyle(
                            Color.tone(priority.tone))
                    } else if card {
                        Label("None", systemImage: "flag").accessibilityLabel("No priority")
                    }
                    if task.assignee_id != nil || card {
                        let person = s.members.first { $0.id == task.assignee_id }
                        Label(person?.name ?? "Unassigned", systemImage: "person.crop.circle")
                    }
                    if let day = task.effectiveDay {
                        Label(day == s.today ? "Today" : s.displayDay(day), systemImage: "calendar")
                            .foregroundStyle(Color.tone(day < s.today && !task.completed ? "coral" : "muted"))
                    } else if card {
                        Label("No date", systemImage: "calendar")
                    }
                    if let due = task.due_on, due != task.effectiveDay {
                        Text("Due " + s.displayDay(due)).foregroundStyle(Color.tone("amber"))
                            .padding(.horizontal, 6).padding(.vertical, 2).background(
                                Color.tone("amber").opacity(0.1), in: Capsule())
                    }
                    ForEach(Array(task.labels.enumerated()), id: \.offset) { _, label in
                        Text(label).foregroundStyle(Color.tone("soft_ink")).padding(.horizontal, 7)
                            .padding(.vertical, 2).background(Color.tone("selected"), in: Capsule())
                    }
                    if task.recurrence != "none" {
                        Image(systemName: "repeat").accessibilityLabel(task.recurrence)
                    }
                    if task.parent_id != nil {
                        Image(systemName: "arrow.turn.down.right").accessibilityLabel("Subtask")
                    }
                    if task.reminder_at != nil { Image(systemName: "bell").accessibilityLabel("Reminder") }
                }.font(.caption).lineLimit(1).foregroundStyle(Color.tone("muted"))
            }.frame(maxWidth: .infinity, alignment: .leading).contentShape(Rectangle())
        }.buttonStyle(.plain)
    }
}

// Let metadata wrap at tag boundaries, including on narrow board cards.
struct TaskTags: Layout {
    func positions(_ views: Subviews, width: CGFloat) -> ([CGPoint], CGFloat) {
        var points = [CGPoint]()
        var x: CGFloat = 0
        var y: CGFloat = 0
        var height: CGFloat = 0
        for view in views {
            let size = view.sizeThatFits(.unspecified)
            if x > 0 && x + size.width > width {
                y += height + 6
                x = 0
                height = 0
            }
            points.append(CGPoint(x: x, y: y))
            x += size.width + 12
            height = max(height, size.height)
        }
        return (points, y + height)
    }
    func sizeThatFits(proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) -> CGSize {
        let width = proposal.width ?? 280
        return CGSize(width: width, height: positions(subviews, width: width).1)
    }
    func placeSubviews(in bounds: CGRect, proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) {
        for (view, point) in zip(subviews, positions(subviews, width: bounds.width).0) {
            let width = min(view.sizeThatFits(.unspecified).width, bounds.width)
            view.place(
                at: CGPoint(x: bounds.minX + point.x, y: bounds.minY + point.y),
                proposal: .init(width: width, height: nil))
        }
    }
}

struct TaskBoard: View {
    let items: [PlannerTask]
    var body: some View {
        HStack(alignment: .top, spacing: 12) {
            ForEach(TaskStatus.allCases, id: \.self) { status in
                TaskColumn(status: status, items: items.filter { $0.status == status })
            }
        }
    }
}

struct TaskColumn: View {
    @Environment(Store.self) var s
    let status: TaskStatus
    let items: [PlannerTask]
    @State var target = false
    var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            HStack {
                Image(systemName: status.icon).foregroundStyle(Color.tone(status.tone))
                Text(status.rawValue).font(.headline)
                Spacer(minLength: 0)
                Text("\(items.count)").monospacedDigit().foregroundStyle(Color.tone("muted"))
            }.padding(5)
            if status == .done && !s.workspace.filters.showCompleted {
                Button("Show completed") { s.workspace.filters.showCompleted = true }
                    .buttonStyle(.borderless).padding(6)
            }
            if items.isEmpty {
                Text("Drop here").font(.callout).foregroundStyle(Color.tone("muted"))
                    .frame(maxWidth: .infinity, minHeight: 80)
                    .overlay(
                        RoundedRectangle(cornerRadius: 10).stroke(
                            Color.tone("line"), style: StrokeStyle(dash: [5, 4])))
            }
            ForEach(items) { task in
                VStack(alignment: .trailing, spacing: 6) {
                    TaskDetails(task: task, card: true)
                    StatusMenu(task: task)
                }.padding(13).background(Color.tone("surface"), in: RoundedRectangle(cornerRadius: 10))
                    .overlay(RoundedRectangle(cornerRadius: 10).stroke(Color.tone("line")))
                    .contextMenu { TaskActions(task: task) }
                    .draggable(s.drag(task))
            }
            Spacer(minLength: 12)
        }.padding(9).frame(minWidth: 0, maxWidth: .infinity, minHeight: 290, alignment: .top)
            .background(Color.tone(target ? "selected" : "sidebar"), in: RoundedRectangle(cornerRadius: 14))
            .contentShape(Rectangle())
            .dropDestination(for: TaskDrag.self) { values, _ in
                guard let task = s.dropped(values) else { return false }
                s.move(task, to: status)
                return true
            } isTargeted: {
                target = $0
            }
    }
}
