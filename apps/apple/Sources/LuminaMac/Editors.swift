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
                    ForEach(Array(["None", "Urgent", "High", "Medium", "Low"].enumerated()), id: \.offset) {
                        i, n in Text(n).tag(i)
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
            if let t = original {
                while !Task.isCancelled {
                    do {
                        let latest = try await s.api.comments(id: t.id)
                        if !Task.isCancelled { comments = latest.items }
                    } catch {
                        if !Task.isCancelled { s.handle(error) }
                        break
                    }
                    try? await Task.sleep(for: .seconds(6))
                }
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

struct JournalEditor: View {
    let original: Entry?
    @Environment(Store.self) var s
    @State var bodyText = ""
    @State var tagText = ""
    @State var key = ""
    @State var entry: Entry?
    @State var ready = false
    @State var saving = false
    @State var conflict = false
    @State var dirty = false
    @State var confirm = false
    @State var debounce: Task<Void, Never>?
    var input: EntryInput { .init(body: bodyText, tags: tags(tagText), version: entry?.version) }
    var body: some View {
        EditorFrame(title: original == nil ? "New reflection" : "Edit reflection") {
            Section("Markdown") {
                TextEditor(text: $bodyText).font(.system(size: 17, design: .serif)).frame(minHeight: 160)
                TextField("Tags (comma-separated)", text: $tagText)
            }
            HStack {
                Text(saving ? "Saving…" : dirty ? "Draft on this Mac" : entry == nil ? "Private" : "Saved").font(
                    .caption)
                Spacer()
                if conflict {
                    Button("Reload latest") {
                        Task {
                            await s.refresh()
                            if let latest = s.entries.first(where: { $0.id == entry?.id }) {
                                entry = latest
                                bodyText = latest.body
                                tagText = latest.tags.joined(separator: ", ")
                                conflict = false
                                dirty = false
                                s.saveDraft(key, Optional<EntryInput>.none)
                            }
                        }
                    }
                }
                if entry != nil {
                    Button("Delete", role: .destructive) {
                        debounce?.cancel()
                        confirm = true
                    }.disabled(saving)
                }
                Button("Save now") { Task { await save() } }.disabled(saving || bodyText.isEmpty || conflict)
            }
        }.task {
            key = "journal." + (original?.id ?? "new")
            entry = original
            let draft = s.draft(key, as: EntryInput.self)
            bodyText = draft?.body ?? original?.body ?? ""
            tagText = (draft?.tags ?? original?.tags ?? []).joined(separator: ", ")
            if let version = draft?.version { entry?.version = version }
            dirty = draft != nil
            ready = true
        }.onChange(of: bodyText) { changed() }.onChange(of: tagText) { changed() }.onDisappear {
            debounce?.cancel()
        }
        .confirmationDialog("Delete this reflection?", isPresented: $confirm) {
            Button("Delete reflection", role: .destructive) {
                s.perform {
                    if let e = entry {
                        _ = try await s.api.deleteEntry(id: e.id, version: e.version)
                        s.saveDraft(key, Optional<EntryInput>.none)
                        s.panel = nil
                    }
                }
            }
        }
    }
    func changed() {
        guard ready else { return }
        dirty = input.body != (entry?.body ?? "") || input.tags != (entry?.tags ?? [])
        guard dirty else {
            s.saveDraft(key, Optional<EntryInput>.none)
            debounce?.cancel()
            return
        }
        s.saveDraft(key, input)
        debounce?.cancel()
        debounce = Task {
            try? await Task.sleep(for: .milliseconds(1100))
            if !Task.isCancelled { Task { await save() } }
        }
    }
    func save() async {
        guard !saving, dirty, !conflict, !bodyText.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty else {
            return
        }
        saving = true
        let snapshot = input
        do {
            let result: Entry
            if let e = entry {
                result = try await s.api.editEntry(id: e.id, snapshot)
            } else {
                result = try await s.api.addEntry(snapshot)
            }
            s.saveDraft(key, Optional<EntryInput>.none)
            entry = result
            key = "journal." + result.id
            dirty = (bodyText != snapshot.body || tags(tagText) != snapshot.tags)
            saving = false
            if dirty { changed() }
            await s.refresh()
        } catch {
            saving = false
            conflict = (error as? ServiceError)?.status == 409
            s.handle(error)
        }
    }
}
