import LuminaCore
import SwiftUI
import UniformTypeIdentifiers

struct TaskDrag: Codable, Transferable {
    let session: UUID
    let id: String
    let version: Int
    static var transferRepresentation: some TransferRepresentation {
        CodableRepresentation(contentType: UTType(exportedAs: "app.lumina.task-reference"))
            .visibility(.ownProcess)
    }
}

extension Store {
    func drag(_ task: PlannerTask) -> TaskDrag {
        .init(session: dragSession, id: task.id, version: task.version)
    }
    func dropped(_ values: [TaskDrag]) -> PlannerTask? {
        guard !busy, let ref = values.first, ref.session == dragSession else { return nil }
        guard let task = visible.first(where: { $0.id == ref.id && $0.version == ref.version }) else {
            error = "This task changed. Check the latest version before moving it."
            return nil
        }
        return task
    }
}

struct TaskCalendar: View {
    @Environment(Store.self) var s
    let items: [PlannerTask]
    let narrow: Bool
    let height: CGFloat
    var focus: Date { s.workspace.anchor ?? s.now }

    var body: some View {
        @Bindable var s = s
        let cal = s.calendar
        let dates = s.workspace.calendarDays(cal, now: s.now)
        let buckets = Dictionary(grouping: items) { $0.effectiveDay ?? "" }
        let undated = buckets[""] ?? []
        let reserved: CGFloat = (narrow ? 350 : 295) + (s.workspace.drawer ? 56 : 0)
        let rowHeight = max(76, min(128, floor((height - reserved) / CGFloat(max(1, dates.count / 7)))))
        VStack(alignment: .leading, spacing: 12) {
            HStack(spacing: 10) {
                Button {
                    shift(-1)
                } label: {
                    Image(systemName: "chevron.left")
                }
                .accessibilityLabel(s.workspace.week ? "Previous week" : "Previous month")
                Button("Today") { s.workspace.anchor = nil }
                Button {
                    shift(1)
                } label: {
                    Image(systemName: "chevron.right")
                }
                .accessibilityLabel(s.workspace.week ? "Next week" : "Next month")
                if !narrow { period(dates) }
                Spacer(minLength: 0)
                Picker("Calendar view", selection: $s.workspace.week) {
                    Text("Month").tag(false)
                    Text("Week").tag(true)
                }.pickerStyle(.segmented).labelsHidden().frame(width: 132)
                Button {
                    s.workspace.drawer.toggle()
                } label: {
                    Label("No date (\(undated.count))", systemImage: "tray")
                }
            }
            if narrow { period(dates) }
            if s.workspace.drawer {
                if undated.isEmpty {
                    Text("No unscheduled tasks in this view.").foregroundStyle(Color.tone("muted"))
                } else {
                    ScrollView(.horizontal) {
                        HStack(spacing: 8) {
                            ForEach(undated) { task in
                                CalendarChip(task: task).frame(width: 172)
                            }
                        }.padding(10)
                    }.background(Color.tone("sidebar"), in: RoundedRectangle(cornerRadius: 10))
                }
            }
            LazyVGrid(
                columns: Array(repeating: GridItem(.flexible(minimum: 0), spacing: 1), count: 7), spacing: 1
            ) {
                ForEach(0..<7, id: \.self) { index in
                    Text(cal.shortWeekdaySymbols[(index + cal.firstWeekday - 1) % 7])
                        .font(.caption.weight(.semibold)).foregroundStyle(Color.tone("muted"))
                        .frame(maxWidth: .infinity, minHeight: 28).background(Color.tone("sidebar"))
                }
                ForEach(dates, id: \.self) { date in
                    let day = s.dayString(date)
                    CalendarDay(
                        day: day, tasks: buckets[day] ?? [],
                        outside: !s.workspace.week && !cal.isDate(date, equalTo: focus, toGranularity: .month),
                        week: s.workspace.week, rowHeight: rowHeight)
                }
            }.padding(1).background(Color.tone("line")).clipShape(RoundedRectangle(cornerRadius: 10))
        }
    }
    func period(_ dates: [Date]) -> some View {
        let f = DateFormatter()
        f.timeZone = s.zone
        f.calendar = s.calendar
        f.dateFormat = "MMMM yyyy"
        var title = f.string(from: focus)
        if s.workspace.week, let first = dates.first, let last = dates.last {
            let range = DateIntervalFormatter()
            range.timeZone = s.zone
            range.calendar = s.calendar
            range.dateTemplate = "MMM d yyyy"
            title = range.string(from: first, to: last)
        }
        return Text(title).font(.system(size: 20, weight: .medium, design: .serif)).lineLimit(1)
    }
    func shift(_ delta: Int) {
        let unit: Calendar.Component = s.workspace.week ? .weekOfYear : .month
        s.workspace.anchor = s.calendar.date(byAdding: unit, value: delta, to: focus)
    }
}

private struct CalendarDay: View {
    @Environment(Store.self) var s
    let day: String
    let tasks: [PlannerTask]
    let outside: Bool
    let week: Bool
    let rowHeight: CGFloat
    @State private var overflow = false
    @State private var target = false
    @State private var hovering = false
    var body: some View {
        let today = day == s.today
        let limit = week ? 5 : rowHeight >= 96 ? 2 : 1
        ZStack(alignment: .topLeading) {
            Button {
                s.newTask(day: day)
            } label: {
                Color.clear.contentShape(Rectangle())
            }.buttonStyle(.plain).accessibilityLabel("New task on \(day)")
            VStack(alignment: .leading, spacing: 3) {
                HStack {
                    Text(String(Int(day.suffix(2)) ?? 0)).font(.callout.weight(today ? .bold : .regular))
                        .frame(width: 23, height: 23)
                        .foregroundStyle(Color.tone(today ? "on_accent" : outside ? "muted" : "ink"))
                        .background(today ? Color.tone("accent") : .clear, in: Circle())
                    Spacer(minLength: 0)
                    if hovering {
                        Image(systemName: "plus").font(.caption).foregroundStyle(Color.tone("accent"))
                    }
                }.allowsHitTesting(false)
                ForEach(tasks.prefix(limit)) { task in CalendarChip(task: task, expanded: week) }
                if tasks.count > limit {
                    Button("+\(tasks.count - limit) more") { overflow = true }
                        .buttonStyle(.borderless).font(.caption).popover(isPresented: $overflow) {
                            ScrollView {
                                VStack(alignment: .leading, spacing: 14) {
                                    Kicker(day)
                                    ForEach(tasks) { task in TaskDetails(task: task).draggable(s.drag(task)) }
                                }.padding()
                            }.frame(width: 300, height: 340)
                        }
                }
            }.padding(4)
        }.frame(maxWidth: .infinity).frame(height: week ? 376 : rowHeight, alignment: .top)
            .background(Color.tone(target ? "selected" : outside ? "sidebar" : "surface"))
            .onHover { hovering = $0 }
            .dropDestination(for: TaskDrag.self) { values, _ in
                guard let task = s.dropped(values) else { return false }
                s.schedule(task, on: day)
                return true
            } isTargeted: {
                target = $0
            }
    }
}

private struct CalendarChip: View {
    @Environment(Store.self) var s
    let task: PlannerTask
    var expanded = false
    var body: some View {
        let tone = task.status == .progress ? "iris" : task.completed ? "muted" : "soft_ink"
        Button {
            s.panel = .task(task)
        } label: {
            VStack(alignment: .leading, spacing: 4) {
                HStack(alignment: .firstTextBaseline, spacing: 4) {
                    Image(systemName: task.status.icon).font(.system(size: 9)).accessibilityLabel(
                        task.status.rawValue)
                    Text(task.title).lineLimit(expanded ? 2 : 1).strikethrough(task.completed)
                        .multilineTextAlignment(.leading)
                    if !expanded, let due = task.due_on, due != task.effectiveDay {
                        Image(systemName: "flag.fill").foregroundStyle(Color.tone("amber")).accessibilityLabel(
                            "Due \(due)")
                    }
                }
                if expanded, let due = task.due_on, due != task.effectiveDay {
                    Text("Due " + s.displayDay(due)).lineLimit(1).foregroundStyle(Color.tone("amber"))
                }
            }.padding(.vertical, expanded ? 6 : 0).font(.caption.weight(.medium)).foregroundStyle(
                Color.tone(tone)
            )
            .padding(.horizontal, 5).frame(maxWidth: .infinity, minHeight: 21, alignment: .leading)
            .background(Color.tone(tone).opacity(0.1), in: RoundedRectangle(cornerRadius: 4))
            .contentShape(Rectangle())
        }.buttonStyle(.plain).help(task.title + (task.due_on.map { " · Due \($0)" } ?? ""))
            .contextMenu { TaskActions(task: task) }.draggable(s.drag(task))
    }
}
