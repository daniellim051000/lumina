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
    @Environment(Store.self) var s
    @State var input = TaskInput(
        completed: false, labels: [], notes: "", priority: 0, recurrence: "none", title: "")
    @State var labelText = ""
    @State var comment = ""
    @State var comments: [Comment] = []
    @State var ready = false
    @FocusState var titleActive: Bool
    @State var confirm = false
    var key: String { "task." + (original?.id ?? "new." + s.page) }
    var members: [Person] { s.projects.first { $0.id == input.project_id }?.members ?? [] }
    var body: some View {
        EditorFrame(title: original == nil ? "Quick capture" : "Task details") {
            Section {
                TextField("Title", text: $input.title).focused($titleActive)
                TextField("Notes", text: $input.notes, axis: .vertical).lineLimit(2...8)
                Picker("Project", selection: $input.project_id) {
                    Text("Personal").tag(String?.none)
                    ForEach(s.projects) { Text($0.name).tag(Optional($0.id)) }
                }.disabled(original != nil).onChange(of: input.project_id) {
                    if ready && original == nil {
                        if !members.contains(where: { $0.id == input.assignee_id }) { input.assignee_id = nil }
                        if !s.tasks.contains(where: {
                            $0.project_id == input.project_id && $0.id == input.parent_id
                        }) {
                            input.parent_id = nil
                        }
                    }
                }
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
                DateField(label: "Reminder", value: $input.reminder_at, zone: s.zone, time: true)
                Picker("Repeat", selection: $input.recurrence) {
                    ForEach(["none", "daily", "weekly", "monthly"], id: \.self) { Text($0.capitalized) }
                }
            }
            if let t = original {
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
                        }.disabled(comment.isEmpty || s.busy)
                    }
                }
            }
            HStack {
                if original != nil {
                    Button("Delete", role: .destructive) { confirm = true }
                    Button("Reload latest") {
                        Task {
                            await s.refresh()
                            if let t = s.tasks.first(where: { $0.id == original?.id }) {
                                input = t.input
                                labelText = input.labels.joined(separator: ", ")
                            }
                        }
                    }
                }
                Spacer()
                Button("Save task") {
                    s.perform {
                        if let t = original {
                            _ = try await s.api.editTask(id: t.id, input)
                        } else {
                            _ = try await s.api.addTask(input)
                        }
                        s.saveDraft(key, Optional<TaskInput>.none)
                        s.panel = nil
                    }
                }.keyboardShortcut(.return, modifiers: .command).disabled(
                    input.title.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty || s.busy)
            }
        }.task {
            input =
                s.draft(key, as: TaskInput.self) ?? original?.input
                ?? .init(
                    completed: false, labels: [], notes: "", priority: 0, project_id: s.project?.id,
                    recurrence: "none", scheduled_on: s.captureDay, title: "")
            labelText = input.labels.joined(separator: ", ")
            ready = true
            titleActive = original == nil
        }.task(id: s.revision) {
            guard let t = original else { return }
            do {
                let latest = try await s.api.comments(id: t.id)
                if !Task.isCancelled { comments = latest.items }
            } catch {
                if !Task.isCancelled { s.handle(error) }
            }
        }.onChange(of: input) { if ready { s.saveDraft(key, input == original?.input ? nil : input) } }
            .confirmationDialog("Delete this task?", isPresented: $confirm) {
                Button("Delete task", role: .destructive) {
                    s.perform {
                        if let t = original {
                            _ = try await s.api.deleteTask(id: t.id, version: input.version ?? t.version)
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
