import LuminaCore
import SwiftUI

struct TaskModule: View {
    @Environment(Store.self) var s
    @Environment(\.accessibilityReduceMotion) var reduce
    @FocusState private var searchFocused: Bool
    @State private var filters = false
    @State private var dailyPopover = false
    @State private var selecting = false
    @State private var selected = Set<String>()

    var body: some View {
        GeometryReader { geo in
            let narrow = geo.size.width < 760
            let rail = geo.size.width >= 990
            let items = s.visible
            let groups =
                s.workspace.layout != .list
                ? [] : s.workspace.groups(items, today: s.today, projects: s.projects, members: s.members)
            let shown = s.workspace.bulkCandidates(groups)
            ScrollView {
                VStack(alignment: .leading, spacing: 18) {
                    header(narrow)
                    controls(narrow, rail)
                    summary(shown)
                    if !s.loaded && s.syncError.isEmpty {
                        ProgressView("Loading tasks")
                    } else {
                        HStack(alignment: .top, spacing: 26) {
                            switch s.workspace.layout {
                            case .list:
                                TaskList(groups: groups, selecting: selecting, selected: $selected)
                            case .board:
                                TaskBoard(items: items)
                            case .calendar:
                                TaskCalendar(items: items, narrow: narrow, height: geo.size.height)
                            }
                            if rail && s.workspace.daily {
                                Rail().frame(width: 266)
                            }
                        }
                    }
                }.frame(maxWidth: 1480, alignment: .leading)
                    .padding(.horizontal, narrow ? 20 : 34).padding(.vertical, narrow ? 10 : 30)
            }
            .onChange(of: shown.map(\.id)) { selected.formIntersection(shown.map(\.id)) }
            .onChange(of: s.workspace.layout) {
                selecting = false
                selected.removeAll()
            }
            .onChange(of: rail) { dailyPopover = false }
        }
    }

    func header(_ narrow: Bool) -> some View {
        @Bindable var s = s
        return VStack(alignment: .leading, spacing: 10) {
            HStack {
                Image(systemName: "sun.horizon")
                Kicker(s.now.formatted(Date.FormatStyle(date: .complete, time: .omitted, timeZone: s.zone)))
            }.foregroundStyle(Color.tone("muted"))
            HStack(spacing: 12) {
                Text("Tasks").font(.system(size: narrow ? 36 : 46, weight: .medium, design: .serif)).tracking(
                    -1.5
                )
                .accessibilityAddTraits(.isHeader)
                Spacer(minLength: 0)
                Picker("Task layout", selection: $s.workspace.layout) {
                    ForEach(TaskLayout.allCases, id: \.self) { layout in
                        Text(layout.rawValue).tag(layout)
                    }
                }.labelsHidden().pickerStyle(.segmented).frame(width: narrow ? 202 : 232)
                Button {
                    s.newTask()
                } label: {
                    Label("New task", systemImage: "plus")
                }.buttonStyle(Primary()).keyboardShortcut("n", modifiers: [.command, .option])
            }
        }
    }

    func controls(_ narrow: Bool, _ rail: Bool) -> some View {
        @Bindable var s = s
        return VStack(spacing: 12) {
            HStack(spacing: 12) {
                HStack {
                    Button {
                        searchFocused = true
                    } label: {
                        Image(systemName: "magnifyingglass")
                    }
                    .buttonStyle(.plain).keyboardShortcut("f").accessibilityLabel("Search tasks")
                    TextField("Search tasks", text: $s.workspace.search)
                        .textFieldStyle(.plain).focused($searchFocused).foregroundStyle(Color.tone("ink"))
                        .onExitCommand {
                            s.workspace.search = ""
                            searchFocused = false
                        }
                    if !s.workspace.search.isEmpty {
                        Button {
                            s.workspace.search = ""
                        } label: {
                            Image(systemName: "xmark.circle.fill")
                        }
                        .buttonStyle(.plain).accessibilityLabel("Clear search")
                    }
                }.padding(.horizontal, 10).frame(height: 34).foregroundStyle(Color.tone("muted"))
                    .background(Color.tone("surface"), in: RoundedRectangle(cornerRadius: 8))
                    .overlay(
                        RoundedRectangle(cornerRadius: 8).stroke(Color.tone(searchFocused ? "accent" : "line")))
                projectMenu
                if !narrow { tools(rail) }
            }
            if narrow {
                HStack(spacing: 14) {
                    tools(rail)
                    Spacer()
                }
            }
        }
    }

    var projectMenu: some View {
        @Bindable var s = s
        let name = s.project?.name ?? (s.workspace.scope == .personal ? "Personal" : "All projects")
        return Menu {
            Picker("Project", selection: $s.workspace.scope) {
                Text("All projects").tag(TaskScope.all)
                Text("Personal").tag(TaskScope.personal)
                ForEach(s.projects) { p in Text(p.name).tag(TaskScope.project(p.id)) }
            }.pickerStyle(.inline)
            Divider()
            if let project = s.project {
                Button("Manage project…") { s.panel = .project(project) }
            }
            Button("New project…") { s.panel = .project(nil) }
            Button("Invitations…") { s.panel = .invites }
        } label: {
            Label(name, systemImage: s.workspace.scope == .personal ? "person" : "folder")
                .lineLimit(1)
        }.menuStyle(.borderlessButton).frame(width: 150).help(name)
    }

    @ViewBuilder func tools(_ rail: Bool) -> some View {
        @Bindable var s = s
        let count = s.workspace.filters.count
        Button {
            filters.toggle()
        } label: {
            Label(count == 0 ? "Filter" : "Filter · \(count)", systemImage: "line.3.horizontal.decrease")
        }.buttonStyle(.plain).foregroundStyle(Color.tone(count == 0 ? "ink" : "accent"))
            .popover(isPresented: $filters) { TaskFilterPanel() }
        Menu {
            Picker("Sort by", selection: $s.workspace.sort) {
                ForEach(TaskSort.allCases, id: \.self) { Text($0.rawValue).tag($0) }
            }.pickerStyle(.inline)
        } label: {
            Label("Sort", systemImage: "arrow.up.arrow.down")
        }
        .menuStyle(.borderlessButton).fixedSize().help("Sort by \(s.workspace.sort.rawValue)")
        if s.workspace.layout == .list {
            Menu {
                Picker("Group by", selection: $s.workspace.grouping) {
                    ForEach(TaskGrouping.allCases, id: \.self) { Text($0.rawValue).tag($0) }
                }.pickerStyle(.inline)
            } label: {
                Label("Group", systemImage: "rectangle.3.group")
            }
            .menuStyle(.borderlessButton).fixedSize().help("Group by \(s.workspace.grouping.rawValue)")
        }
        Button {
            if rail {
                withAnimation(reduce ? nil : .easeInOut(duration: 0.16)) { s.workspace.daily.toggle() }
            } else {
                dailyPopover.toggle()
            }
        } label: {
            Label("Daily tools", systemImage: "sidebar.right")
        }.buttonStyle(.plain).foregroundStyle(
            Color.tone((rail && s.workspace.daily) || dailyPopover ? "accent" : "ink")
        )
        .accessibilityValue((rail && s.workspace.daily) || dailyPopover ? "Expanded" : "Collapsed")
        .popover(isPresented: $dailyPopover) {
            ScrollView { Rail().padding(18) }.frame(width: 300, height: 550)
        }
    }

    func summary(_ shown: [PlannerTask]) -> some View {
        @Bindable var s = s
        let chosen = shown.filter { selected.contains($0.id) }
        let drafts = s.recoverable
        return HStack(spacing: 14) {
            Toggle("Show completed", isOn: $s.workspace.filters.showCompleted)
            Button("Reset") {
                s.workspace = TaskWorkspace()
                selecting = false
                selected.removeAll()
            }.help("Reset filters, search, grouping, sort and layout")
            Spacer(minLength: 0)
            if !drafts.isEmpty && !selecting {
                Menu("Drafts (\(drafts.count))") {
                    ForEach(drafts) { draft in
                        let project = s.projects.first { $0.id == draft.input.project_id }
                        let scope = draft.input.project_id == nil ? "Personal" : project?.name ?? "Unavailable"
                        let title =
                            draft.input.title.isEmpty ? "Untitled" : String(draft.input.title.prefix(54))
                        let date = draft.input.scheduled_on.map { " · " + s.displayDay($0) } ?? ""
                        Button("\(scope)\(date) · \(title)") {
                            s.panel = .task(nil, seed: draft)
                        }
                    }
                }.menuStyle(.borderlessButton).fixedSize()
            }
            if s.workspace.layout == .list {
                if selecting {
                    Button("Complete (\(chosen.count))") {
                        s.perform {
                            _ = try await s.api.bulkTasks(
                                .init(
                                    completed: true,
                                    tasks: chosen.map {
                                        .init(id: $0.id, version: $0.version)
                                    }))
                            selecting = false
                            selected.removeAll()
                        }
                    }.disabled(chosen.isEmpty || s.busy)
                }
                Button(selecting ? "Cancel" : "Select") {
                    selecting.toggle()
                    selected.removeAll()
                }
            }
        }.buttonStyle(.borderless).font(.callout).foregroundStyle(Color.tone("muted"))
    }
}

struct TaskFilterPanel: View {
    @Environment(Store.self) var s
    var body: some View {
        @Bindable var s = s
        let labels = Set(s.tasks.flatMap(\.labels)).union(s.workspace.filters.labels).sorted()
        VStack(alignment: .leading, spacing: 14) {
            HStack {
                Text("Filter tasks").font(.headline)
                Spacer()
                Button("Clear filters") { s.workspace.filters = TaskFilters() }.buttonStyle(.borderless)
            }
            Divider()
            LabeledContent("Status") {
                Picker("Status", selection: $s.workspace.filters.status) {
                    ForEach(TaskFilter.allCases, id: \.self) { Text($0.rawValue).tag($0) }
                }.labelsHidden().frame(maxWidth: .infinity, alignment: .trailing)
            }
            LabeledContent("Date") {
                Picker("Date", selection: $s.workspace.filters.date) {
                    ForEach(DateFilter.allCases, id: \.self) { Text($0.rawValue).tag($0) }
                }.labelsHidden().frame(maxWidth: .infinity, alignment: .trailing)
            }
            .onChange(of: s.workspace.filters.date) {
                if s.workspace.filters.date == .range {
                    s.workspace.filters.start = s.workspace.filters.start ?? s.today
                    s.workspace.filters.end = s.workspace.filters.end ?? s.today
                }
            }
            if s.workspace.filters.date == .range {
                DatePicker("From", selection: binding($s.workspace.filters.start), displayedComponents: .date)
                DatePicker("Through", selection: binding($s.workspace.filters.end), displayedComponents: .date)
                if (s.workspace.filters.start ?? s.today) > (s.workspace.filters.end ?? s.today) {
                    Text("End date must be on or after start.").foregroundStyle(Color.tone("coral"))
                }
            }
            LabeledContent("Priority") {
                Picker("Priority", selection: $s.workspace.filters.priority) {
                    Text("All").tag(Int?.none)
                    ForEach(TaskPriority.allCases, id: \.rawValue) { Text($0.label).tag(Optional($0.rawValue)) }
                    Text("None").tag(Optional(0))
                }.labelsHidden().frame(maxWidth: .infinity, alignment: .trailing)
            }
            LabeledContent("Assignee") {
                Picker("Assignee", selection: $s.workspace.filters.assignment) {
                    Text("All").tag(Assignment.all)
                    Text("Me").tag(Assignment.me)
                    Text("Unassigned").tag(Assignment.unassigned)
                    ForEach(s.members) { Text($0.name).tag(Assignment.member($0.id)) }
                }.labelsHidden().frame(maxWidth: .infinity, alignment: .trailing)
            }
            if !labels.isEmpty {
                Kicker("Any of these labels")
                ScrollView {
                    LazyVStack(alignment: .leading) {
                        ForEach(labels, id: \.self) { label in
                            Toggle(
                                label,
                                isOn: Binding(
                                    get: { s.workspace.filters.labels.contains(label) },
                                    set: {
                                        if $0 {
                                            s.workspace.filters.labels.insert(label)
                                        } else {
                                            s.workspace.filters.labels.remove(label)
                                        }
                                    }))
                        }
                    }
                }.frame(height: min(132, CGFloat(labels.count) * 24))
            }
        }.environment(\.calendar, s.calendar).environment(\.timeZone, s.zone).padding(20).frame(width: 322)
            .background(Color.tone("surface")).foregroundStyle(Color.tone("ink"))
    }
    func binding(_ day: Binding<String?>) -> Binding<Date> {
        let f = DateFormatter()
        f.locale = Locale(identifier: "en_US_POSIX")
        f.timeZone = s.zone
        f.dateFormat = "yyyy-MM-dd"
        return Binding(
            get: { f.date(from: day.wrappedValue ?? s.today) ?? s.now },
            set: { day.wrappedValue = s.dayString($0) })
    }
}
