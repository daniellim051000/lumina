import LuminaCore
import SwiftUI

struct EditorFrame<Content: View>: View {
    let title: String
    @ViewBuilder var content: () -> Content
    @Environment(Store.self) var s
    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            HStack {
                Text(title).font(.system(size: 26, weight: .medium, design: .serif))
                Spacer()
                Button {
                    s.panel = nil
                } label: {
                    Image(systemName: "xmark.circle")
                }.buttonStyle(.plain).accessibilityLabel("Close").keyboardShortcut(.cancelAction)
            }.padding(20)
            Divider()
            Form { content() }.formStyle(.grouped).scrollContentBackground(.hidden)
        }.frame(maxWidth: .infinity).background(Color.tone("canvas")).foregroundStyle(Color.tone("ink"))
    }
}
extension Binding where Value == String? {
    var string: Binding<String> {
        .init(get: { wrappedValue ?? "" }, set: { wrappedValue = $0.isEmpty ? nil : $0 })
    }
}
func tags(_ text: String) -> [String] {
    text.components(separatedBy: ",").map { $0.trimmingCharacters(in: .whitespaces) }.filter { !$0.isEmpty }
}
struct TaskEditor: View {
    let original: PlannerTask?
    var seed: TaskSeed?
    @State private var quick = TaskSeed(.capture())
    @State private var generation = -1
    @State private var baseline: TaskInput?
    @State private var initial: TaskInput?
    @State private var discard = false
    @Environment(Store.self) var s
    @State var input = TaskInput(
        completed: false, labels: [], notes: "", priority: 0, recurrence: "none", title: "")
    @State var labelText = ""
    @State var comment = ""
    @State var comments: [Comment] = []
    @State var ready = false
    @FocusState var titleActive: Bool
    @State var confirm = false
    var key: String { original.map { "task." + $0.id } ?? seed?.key ?? quick.key }
    var unavailable: Bool { !s.canAccess(input.project_id) }
    var stale: Bool {
        guard let original, ready else { return false }
        return s.tasks.first { $0.id == original.id }?.version != input.version
    }
    var heading: String {
        if original != nil { return "Task details" }
        if seed?.recovered == true { return "Recover draft" }
        return seed == nil ? "Quick capture" : "New task"
    }
    var members: [Person] { s.projects.first { $0.id == input.project_id }?.members ?? [] }
    var actions: some View {
        VStack(spacing: 0) {
            Divider()
            HStack {
                if original != nil {
                    Button("Delete", role: .destructive) { confirm = true }.disabled(
                        stale || unavailable || s.busy)
                    Button("Reload latest") {
                        Task {
                            await s.refresh()
                            guard s.epoch == generation, s.syncError.isEmpty else { return }
                            if let t = s.tasks.first(where: { $0.id == original?.id }) {
                                baseline = t.input
                                input = t.input
                                s.error = ""
                                labelText = input.labels.joined(separator: ", ")
                            }
                        }
                    }
                }
                if original == nil {
                    Button("Discard draft", role: .destructive) { discard = true }.disabled(s.busy)
                }
                Spacer()
                Button("Save task") {
                    let input = input
                    s.perform {
                        guard generation == s.epoch, s.canAccess(input.project_id) else {
                            throw ServiceErrorLocal("This project is unavailable.")
                        }
                        let saved: PlannerTask
                        if let t = original {
                            saved = try await s.api.editTask(id: t.id, input)
                        } else {
                            saved = try await s.api.addTask(input)
                        }
                        guard s.epoch == generation else { return }
                        s.acceptTask(saved)
                        ready = false
                        s.saveDraft(key, Optional<TaskInput>.none)
                        s.panel = nil
                    }
                }.buttonStyle(.borderedProminent).keyboardShortcut(.return, modifiers: .command).disabled(
                    input.title.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty || s.busy || unavailable
                        || stale || input.pastDeadline || !ready)
            }.padding(.horizontal, 20).padding(.vertical, 12)
        }.background(Color.tone("canvas")).foregroundStyle(Color.tone("ink"))
    }
    var body: some View {
        EditorFrame(title: heading) {
            if unavailable {
                Text("This project is unavailable. Your draft stays on this Mac.").foregroundStyle(
                    Color.tone("coral"))
            } else if stale {
                Text("This task changed or was removed. Copy any edits you need before reloading.")
                    .foregroundStyle(Color.tone("coral"))
            }
            Section {
                TextField("Title", text: $input.title).focused($titleActive)
                TextField("Notes", text: $input.notes, axis: .vertical).lineLimit(2...8)
                Picker("Project", selection: $input.project_id) {
                    Text("Personal · Private").tag(String?.none)
                    if unavailable { Text("Unavailable project").tag(input.project_id) }
                    ForEach(s.projects) { Text($0.name).tag(Optional($0.id)) }
                }.disabled(original != nil || unavailable).onChange(of: input.project_id) {
                    if ready && original == nil {
                        if !members.contains(where: { $0.id == input.assignee_id }) { input.assignee_id = nil }
                        if !s.tasks.contains(where: {
                            $0.project_id == input.project_id && $0.id == input.parent_id
                        }) {
                            input.parent_id = nil
                        }
                    }
                }
                Picker("Status", selection: $input.status) {
                    ForEach(TaskStatus.allCases, id: \.self) { Text($0.rawValue).tag($0) }
                }.pickerStyle(.segmented)
                if input.project_id != nil {
                    Picker("Assigned to", selection: $input.assignee_id) {
                        Text("Unassigned").tag(String?.none)
                        ForEach(members) { Text($0.name).tag(Optional($0.id)) }
                    }
                }
                Picker("Parent task", selection: $input.parent_id) {
                    Text("None").tag(String?.none)
                    ForEach(
                        s.tasks.filter {
                            $0.project_id == input.project_id && $0.parent_id == nil && $0.id != original?.id
                        }
                    ) { Text($0.title).tag(Optional($0.id)) }
                }
                Picker("Priority", selection: $input.priority) {
                    Text("None").tag(0)
                    ForEach(TaskPriority.allCases, id: \.rawValue) { priority in
                        Text(priority.label).tag(priority.rawValue)
                    }
                }
                TextField("Labels (comma-separated)", text: $labelText).onChange(of: labelText) {
                    input.labels = tags(labelText)
                }
            }
            Section("Schedule") {
                DateField(label: "Scheduled", value: $input.scheduled_on, zone: s.zone)
                DateField(label: "Due", value: $input.due_on, zone: s.zone)
                if input.pastDeadline {
                    Text("Schedule on or before the due date.").foregroundStyle(Color.tone("coral"))
                }
                DateField(label: "Reminder", value: $input.reminder_at, zone: s.zone, time: true)
                Picker("Repeat", selection: $input.recurrence) {
                    ForEach(["none", "daily", "weekly", "monthly"], id: \.self) { Text($0.capitalized) }
                }
            }
            if let t = original, t.project_id != nil, s.canAccess(t.project_id) {
                Section("Comments") {
                    ForEach(comments) { c in
                        VStack(alignment: .leading) {
                            Text(c.author.name).font(.caption.bold())
                            Text(c.body)
                        }
                    }
                    HStack {
                        TextField("Write a comment", text: $comment)
                        Button("Post") {
                            s.perform {
                                let c = try await s.api.addComment(id: t.id, .init(body: comment))
                                if !comments.contains(where: { $0.id == c.id }) { comments.append(c) }
                                comment = ""
                            }
                        }.disabled(comment.isEmpty || s.busy || unavailable)
                    }
                }
            }
        }.safeAreaInset(edge: .bottom, spacing: 0) {
            actions
        }.disabled(s.busy).interactiveDismissDisabled(s.busy).task {
            generation = s.epoch
            baseline = original?.input ?? (seed?.recovered == true ? nil : (seed ?? quick).input)
            let draft = s.draft(key, as: TaskInput.self)
            input = seed?.input ?? draft ?? original?.input ?? quick.input
            if let original {
                input.project_id = original.project_id
                if input.in_progress == nil { input.in_progress = original.status == .progress }
            }
            let status = input.status
            input.status = status
            initial = input
            labelText = input.labels.joined(separator: ", ")
            ready = true
            titleActive = original == nil
        }.task(id: s.revision) {
            guard let t = original, t.project_id != nil, s.canAccess(t.project_id) else {
                comments = []
                return
            }
            do {
                let latest = try await s.api.comments(id: t.id)
                if !Task.isCancelled { comments = latest.items }
            } catch {
                if !Task.isCancelled && generation == s.epoch { s.handle(error) }
            }
        }.onChange(of: input) {
            guard ready, generation == s.epoch else { return }
            if let initial {
                self.initial = nil
                if input == initial { return }
            }
            s.saveDraft(key, input == baseline ? nil : input)
        }
        .confirmationDialog("Discard this draft?", isPresented: $discard) {
            Button("Discard", role: .destructive) {
                ready = false
                s.saveDraft(key, Optional<TaskInput>.none)
                s.panel = nil
            }
        }
        .confirmationDialog("Delete this task?", isPresented: $confirm) {
            Button("Delete task", role: .destructive) {
                s.perform {
                    if let t = original {
                        _ = try await s.api.deleteTask(id: t.id, version: input.version ?? t.version)
                        guard s.epoch == generation else { return }
                        s.tasks.removeAll { $0.id == t.id }
                        ready = false
                        s.saveDraft(key, Optional<TaskInput>.none)
                        s.panel = nil
                    }
                }
            }
        }
    }
}
struct DateField: View {
    let label: String
    @Binding var value: String?
    let zone: TimeZone
    var time = false
    var formatter: DateFormatter {
        let f = DateFormatter()
        f.locale = .init(identifier: "en_US_POSIX")
        f.timeZone = zone
        f.dateFormat = "yyyy-MM-dd"
        return f
    }
    func encode(_ date: Date) -> String {
        time ? ISO8601DateFormatter().string(from: date) : formatter.string(from: date)
    }
    var body: some View {
        HStack {
            Toggle(label, isOn: .init(get: { value != nil }, set: { value = $0 ? encode(.now) : nil }))
            if value != nil {
                DatePicker(
                    label,
                    selection: .init(
                        get: { (time ? instant(value) : formatter.date(from: value ?? "")) ?? Date() },
                        set: { value = encode($0) }),
                    displayedComponents: time ? [.date, .hourAndMinute] : [.date]
                ).labelsHidden().environment(\.timeZone, zone)
            }
        }
    }
}
